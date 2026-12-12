// SPDX-License-Identifier: GPL-3.0-or-later

using System.Net;

namespace MouseBridge.Windows;

internal sealed class UpdateChecker : IDisposable
{
    private static readonly string LastCheck = Path.Combine(AppPaths.DirectoryPath, "last-update-check");
    private static readonly HttpClient FeedClient = new() { MaxResponseContentBufferSize = 16384, Timeout = TimeSpan.FromSeconds(20) };
    private static readonly HttpClient PackageClient = new() { MaxResponseContentBufferSize = WindowsUpdate.MaxPackageBytes };
    private readonly CancellationTokenSource _stop = new();
    private readonly System.Windows.Forms.Timer _timer = new() { Interval = 15000 };
    private readonly Func<bool> _enabled;
    private readonly Action _shutdown;
    private bool _busy;

    internal UpdateChecker(Func<bool> enabled, Action shutdown)
    {
        _enabled = enabled;
        _shutdown = shutdown;
        MenuItem = new ToolStripMenuItem(Strings.CheckUpdates, null, async (_, _) => await CheckAsync(true));
        _timer.Tick += async (_, _) =>
        {
            _timer.Interval = 15 * 60 * 1000;
            await CheckAsync(false);
        };
        _timer.Start();
    }

    internal ToolStripMenuItem MenuItem { get; }

    internal static bool Due(DateTime now, DateTime last) => last > now || now - last >= TimeSpan.FromDays(1);

    private async Task CheckAsync(bool manual)
    {
        if (_busy || _stop.IsCancellationRequested || (!manual && !_enabled())) return;
        _busy = true;
        CancellationToken token = _stop.Token;
        try
        {
            if (!manual && !Due(DateTime.UtcNow, File.GetLastWriteTimeUtc(LastCheck))) return;
            MenuItem.Enabled = false;
            MenuItem.Text = Strings.Checking;
            File.WriteAllText(LastCheck, DateTime.UtcNow.ToString("O"));
            using var response = await FeedClient.GetAsync(WindowsUpdate.Feed, token);
            if (response.StatusCode == HttpStatusCode.NotFound)
            {
                if (manual) MessageBox.Show(Strings.NoFeed, Strings.ProductName);
                return;
            }
            response.EnsureSuccessStatusCode();
            WindowsUpdate update = WindowsUpdate.Parse(await response.Content.ReadAsByteArrayAsync(token));
            if (!manual && !_enabled()) return;
            if (!update.IsNewer)
            {
                if (manual) MessageBox.Show(Strings.UpToDate, Strings.ProductName);
                return;
            }
            if (MessageBox.Show(string.Format(Strings.InstallUpdate, update.Version, WindowsUpdate.DisplayVersion),
                    Strings.ProductName, MessageBoxButtons.YesNo, MessageBoxIcon.Information, MessageBoxDefaultButton.Button2)
                != DialogResult.Yes) return;

            MenuItem.Text = Strings.Downloading;
            byte[] archive = await PackageClient.GetByteArrayAsync(update.Url, token);
            token.ThrowIfCancellationRequested();
            UpdateInstaller.Stage(update, archive);
            _shutdown();
        }
        catch (Exception e) when (!token.IsCancellationRequested)
        {
            DiagnosticLog.Shared.Write($"Update check failed: {e.Message}");
            if (manual || MenuItem.Text == Strings.Downloading)
                MessageBox.Show(e.Message, Strings.UpdateFailed, MessageBoxButtons.OK, MessageBoxIcon.Error);
        }
        catch (Exception) when (token.IsCancellationRequested) { }
        finally
        {
            _busy = false;
            if (!token.IsCancellationRequested)
            {
                MenuItem.Text = Strings.CheckUpdates;
                MenuItem.Enabled = true;
            }
        }
    }

    public void Dispose()
    {
        _timer.Dispose();
        _stop.Cancel();
        _stop.Dispose();
    }
}
