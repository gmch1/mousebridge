// SPDX-License-Identifier: GPL-3.0-or-later

using System.Runtime.InteropServices;

namespace MouseBridge.Windows;

internal sealed record HidppStatus(
    bool Connected,
    bool BackendRunning,
    ushort UsagePage,
    ushort Usage,
    int InputReportLength,
    int OutputReportLength,
    IReadOnlyList<int> SupportedDpis,
    bool DpisFromDevice,
    int? CurrentDpi,
    string? LastError)
{
    public static HidppStatus Stopped { get; } = new(false, false, 0, 0, 0, 0, [], false, null, null);
}

internal sealed class HidppController : IAsyncDisposable
{
    private readonly object _stateGate = new();
    private readonly Func<int> _desiredDpi;
    private readonly DiagnosticLog _log;
    private readonly CancellationTokenSource _stop = new();
    private Task? _worker;
    private readonly SemaphoreSlim _dpiChanged = new(0, 1);
    private HidppStatus _status = HidppStatus.Stopped;

    public HidppController(Func<int> desiredDpi, DiagnosticLog? log = null)
    {
        _desiredDpi = desiredDpi;
        _log = log ?? DiagnosticLog.Shared;
    }

    public event EventHandler<HidppStatus>? StatusChanged;

    public HidppStatus Status
    {
        get { lock (_stateGate) return _status; }
    }

    public void Start()
    {
        lock (_stateGate)
        {
            if (_worker is not null) return;
            _status = _status with { BackendRunning = true, LastError = null };
            _worker = Task.Run(() => WorkerAsync(_stop.Token));
        }
        PublishStatus();
    }

    // Only the device worker writes DPI. Coalesce slider/config changes and always
    // read the latest request, so no queued write can follow the exit restore.
    public void RequestDpiChange()
    {
        if (_dpiChanged.CurrentCount == 0) _dpiChanged.Release();
    }

    internal static async Task<int?> ApplyDpiAsync(HidppSession session, byte feature, int dpi, CancellationToken token)
    {
        HidppMessage? response = await session.RequestAsync(
            feature, 3, [0, (byte)(dpi >> 8), (byte)dpi], token).ConfigureAwait(false);
        if (response is null) return null;
        return await ReadDpiAsync(session, feature, token).ConfigureAwait(false);
    }

    private async Task WorkerAsync(CancellationToken cancellationToken)
    {
        while (!cancellationToken.IsCancellationRequested)
        {
            bool connected = false;
            try
            {
                IReadOnlyList<HidInterfaceInfo> candidates = HidDeviceEnumerator.EnumerateM750(_log);
                if (candidates.Count == 0)
                {
                    UpdateStatus(status => status with { Connected = false, LastError = "No readable/writeable VID_046D&PID_B02C HID interface was found." });
                }
                foreach (HidInterfaceInfo candidate in candidates)
                {
                    cancellationToken.ThrowIfCancellationRequested();
                    if (await TryRunCandidateAsync(candidate, cancellationToken).ConfigureAwait(false))
                    {
                        connected = true;
                        break;
                    }
                }
            }
            catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
            {
                break;
            }
            catch (Exception exception)
            {
                _log.Write($"HID++ worker failed: {exception.GetType().Name}: {exception.Message}");
                UpdateStatus(status => status with { Connected = false, LastError = exception.Message });
            }

            if (cancellationToken.IsCancellationRequested) break;
            if (!connected) UpdateStatus(status => status with { Connected = false });
            try
            {
                await Task.Delay(TimeSpan.FromSeconds(5), cancellationToken).ConfigureAwait(false);
            }
            catch (OperationCanceledException) { break; }
        }
    }

    private async Task<bool> TryRunCandidateAsync(HidInterfaceInfo candidate, CancellationToken cancellationToken)
    {
        if (candidate.InputReportLength < 7 || candidate.OutputReportLength < HidppProtocol.FrameLength)
        {
            _log.Write($"HID++ candidate rejected for report lengths input={candidate.InputReportLength} output={candidate.OutputReportLength}");
            return false;
        }

        Microsoft.Win32.SafeHandles.SafeFileHandle handle = NativeMethods.CreateFileW(
            candidate.Path,
            NativeMethods.GenericRead | NativeMethods.GenericWrite,
            NativeMethods.FileShareRead | NativeMethods.FileShareWrite,
            0,
            NativeMethods.OpenExisting,
            NativeMethods.FileFlagOverlapped,
            0);
        if (handle.IsInvalid)
        {
            handle.Dispose();
            _log.Write($"HID++ candidate reopen failed error={Marshal.GetLastWin32Error()}");
            return false;
        }

        await using HidppSession session = new(handle, candidate.InputReportLength, candidate.OutputReportLength, _log);
        session.Start();
        HidppMessage? root = await session.RequestAsync(
            0,
            0,
            [(byte)(HidppProtocol.AdjustableDpiFeature >> 8), (byte)(HidppProtocol.AdjustableDpiFeature & 0xFF), 0],
            cancellationToken).ConfigureAwait(false);
        byte feature = root?.Parameters.FirstOrDefault() ?? 0;
        if (feature == 0)
        {
            _log.Write("HID interface rejected: Adjustable DPI feature 0x2201 not reported");
            return false;
        }

        IReadOnlyList<int> dpis = await ReadSupportedDpisAsync(session, feature, cancellationToken).ConfigureAwait(false);
        bool fromDevice = dpis.Count > 0;
        if (!fromDevice)
        {
            // Compatibility fallback is surfaced explicitly and is not used to identify the interface.
            dpis = Enumerable.Range(0, 37).Select(index => 400 + index * 100).ToArray();
        }
        int? current = await ReadDpiAsync(session, feature, cancellationToken).ConfigureAwait(false);

        cancellationToken.ThrowIfCancellationRequested();
        UpdateStatus(_ => new HidppStatus(true, true, candidate.UsagePage, candidate.Usage,
            candidate.InputReportLength, candidate.OutputReportLength, dpis, fromDevice, current, null));
        _log.Write($"HID++ connected feature={feature:X2} dpiCount={dpis.Count} fromDevice={fromDevice} current={current}");
        using CancellationTokenSource wait = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
        bool wrote = false;
        try
        {
            while (!session.Disconnected.IsCompleted)
            {
                cancellationToken.ThrowIfCancellationRequested();
                int requested = _desiredDpi();
                int dpi = dpis.OrderBy(value => Math.Abs(value - requested)).ThenBy(value => value).First();
                if (current is null)
                {
                    UpdateStatus(status => status with { LastError = "Cannot read original DPI. Reconnecting." });
                    return false;
                }
                if (Status.CurrentDpi != dpi)
                {
                    wrote = true;
                    int? actual = await ApplyDpiAsync(session, feature, dpi, cancellationToken).ConfigureAwait(false);
                    string? error = actual == dpi ? null : $"DPI verification failed: requested {dpi}, read {actual?.ToString() ?? "unknown"}.";
                    if (error is not null) _log.Write(error);
                    UpdateStatus(status => status with { CurrentDpi = actual, LastError = error });
                }
                Task change = _dpiChanged.WaitAsync(wait.Token);
                if (await Task.WhenAny(change, session.Disconnected).ConfigureAwait(false) != change) break;
                await change.ConfigureAwait(false);
            }
        }
        finally
        {
            wait.Cancel();
            if (wrote && current.HasValue && !session.Disconnected.IsCompleted)
            {
                using CancellationTokenSource restore = new(TimeSpan.FromMilliseconds(1800));
                try
                {
                    int? actual = await ApplyDpiAsync(session, feature, current.Value, restore.Token).ConfigureAwait(false);
                    _log.Write($"DPI restore value={current} verified={actual == current}");
                }
                catch (OperationCanceledException) { _log.Write("DPI restore timed out"); }
            }
            UpdateStatus(status => status with { Connected = false, CurrentDpi = null, SupportedDpis = [],
                LastError = status.LastError ?? "Device disconnected." });
        }
        return true;
    }

    private static async Task<IReadOnlyList<int>> ReadSupportedDpisAsync(HidppSession session, byte feature, CancellationToken cancellationToken)
    {
        List<byte> bytes = [];
        for (byte page = 0; page < 16; page++)
        {
            HidppMessage? response = await session.RequestAsync(feature, 1, [0, 0, page], cancellationToken).ConfigureAwait(false);
            if (response is null || !HidppProtocol.AppendPage(bytes, response.Value.Parameters, out bool complete))
                return [];
            if (complete) return HidppProtocol.DecodeDpiList(bytes.ToArray()).Where(dpi => dpi is >= 400 and <= 4000).ToArray();
        }
        return []; // Never use a truncated or unterminated list.
    }

    private static async Task<int?> ReadDpiAsync(HidppSession session, byte feature, CancellationToken cancellationToken)
    {
        HidppMessage? response = await session.RequestAsync(feature, 2, [0], cancellationToken).ConfigureAwait(false);
        if (response is null || response.Value.Parameters is not [0, _, _, ..]) return null;
        byte[] parameters = response.Value.Parameters;
        int current = (parameters[1] << 8) | parameters[2];
        if (current == 0 && parameters.Length >= 5) current = (parameters[3] << 8) | parameters[4];
        return current is >= 400 and <= 4000 ? current : null;
    }

    private void UpdateStatus(Func<HidppStatus, HidppStatus> update)
    {
        lock (_stateGate) _status = update(_status);
        PublishStatus();
    }

    private void PublishStatus() => StatusChanged?.Invoke(this, Status);

    public async ValueTask DisposeAsync()
    {
        _stop.Cancel();
        Task? worker;
        lock (_stateGate) worker = _worker;
        if (worker is not null)
        {
            try { await worker.WaitAsync(TimeSpan.FromSeconds(3)).ConfigureAwait(false); } catch { }
        }
        if (worker is null || worker.IsCompleted)
        {
            _dpiChanged.Dispose();
            _stop.Dispose();
        }
        UpdateStatus(status => status with { Connected = false, BackendRunning = false });
    }
}

internal sealed class HidppSession : IAsyncDisposable
{
    private sealed record Pending(byte Feature, byte Function, TaskCompletionSource<HidppMessage?> Completion);

    private readonly Stream _stream;
    private readonly int _inputReportLength;
    private readonly int _outputReportLength;
    private readonly DiagnosticLog _log;
    private readonly CancellationTokenSource _abort = new();
    private readonly SemaphoreSlim _requestGate = new(1, 1);
    private readonly object _pendingGate = new();
    private readonly TaskCompletionSource _disconnected = new(TaskCreationOptions.RunContinuationsAsynchronously);
    private Pending? _pending;
    private Task? _reader;

    public HidppSession(Microsoft.Win32.SafeHandles.SafeFileHandle handle, int inputReportLength, int outputReportLength, DiagnosticLog log)
        // HID reports must reach the device immediately while a read is pending.
        : this(new FileStream(handle, FileAccess.ReadWrite, bufferSize: 1, isAsync: true), inputReportLength, outputReportLength, log) { }

    internal HidppSession(Stream stream, int inputReportLength, int outputReportLength, DiagnosticLog log)
    {
        _stream = stream;
        _inputReportLength = inputReportLength;
        _outputReportLength = outputReportLength;
        _log = log;
    }

    public Task Disconnected => _disconnected.Task;

    public void Start() => _reader ??= Task.Run(() => ReadLoopAsync(_abort.Token));

    public async Task<HidppMessage?> RequestAsync(byte feature, byte function, byte[] parameters, CancellationToken cancellationToken)
    {
        await _requestGate.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            cancellationToken.ThrowIfCancellationRequested();
            TaskCompletionSource<HidppMessage?> completion = new(TaskCreationOptions.RunContinuationsAsynchronously);
            Pending pending = new(feature, function, completion);
            lock (_pendingGate)
            {
                if (_disconnected.Task.IsCompleted) return null;
                _pending = pending;
            }
            try
            {
                byte[] frame = HidppProtocol.BuildRequest(feature, function, parameters, _outputReportLength);
                using CancellationTokenSource timeout = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken, _abort.Token);
                timeout.CancelAfter(TimeSpan.FromMilliseconds(1800));
                await _stream.WriteAsync(frame, timeout.Token).ConfigureAwait(false);
                HidppMessage? response = await completion.Task.WaitAsync(timeout.Token).ConfigureAwait(false);
                if (response is { IsError: true } error)
                {
                    _log.Write($"HID++ error feature={feature:X2} function={function} code={error.ErrorCode:X2}");
                    return null;
                }
                return response;
            }
            catch (OperationCanceledException) when (!cancellationToken.IsCancellationRequested && !_abort.IsCancellationRequested)
            {
                _log.Write($"HID++ request timeout feature={feature:X2} function={function}");
                return null;
            }
            catch (Exception exception) when (exception is IOException or ObjectDisposedException or OperationCanceledException)
            {
                if (!cancellationToken.IsCancellationRequested)
                    _log.Write($"HID++ request failed feature={feature:X2} function={function} type={exception.GetType().Name}");
                return null;
            }
            finally
            {
                lock (_pendingGate) if (ReferenceEquals(_pending, pending)) _pending = null;
            }
        }
        finally
        {
            _requestGate.Release();
        }
    }

    private async Task ReadLoopAsync(CancellationToken cancellationToken)
    {
        byte[] buffer = new byte[_inputReportLength];
        try
        {
            while (!cancellationToken.IsCancellationRequested)
            {
                int count = await _stream.ReadAsync(buffer, cancellationToken).ConfigureAwait(false);
                if (count == 0) break;
                if (!HidppProtocol.TryParse(buffer.AsSpan(0, count), out HidppMessage message)) continue;
                Pending? pending;
                lock (_pendingGate) pending = _pending;
                if (pending is not null &&
                    message.DeviceIndex == 0xFF && message.FeatureIndex == pending.Feature &&
                    message.Function == pending.Function &&
                    message.SoftwareId == HidppProtocol.SoftwareId)
                {
                    pending.Completion.TrySetResult(message);
                }
            }
        }
        catch (Exception exception) when (exception is IOException or ObjectDisposedException or OperationCanceledException)
        {
            if (!cancellationToken.IsCancellationRequested) _log.Write($"HID++ read loop ended: {exception.GetType().Name}");
        }
        finally
        {
            Pending? pending;
            lock (_pendingGate) { pending = _pending; _pending = null; _disconnected.TrySetResult(); }
            pending?.Completion.TrySetResult(null);
        }
    }

    public void Abort()
    {
        if (_abort.IsCancellationRequested) return;
        _abort.Cancel();
        _stream.Dispose();
    }

    public async ValueTask DisposeAsync()
    {
        Abort();
        if (_reader is not null)
        {
            try { await _reader.ConfigureAwait(false); } catch { }
        }
        _requestGate.Dispose();
        _abort.Dispose();
    }
}
