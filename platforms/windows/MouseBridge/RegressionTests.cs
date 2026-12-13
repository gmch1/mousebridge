// SPDX-License-Identifier: GPL-3.0-or-later

using System.IO.Compression;
using System.Security.Cryptography;
using System.Text.Json;
using System.Threading.Channels;
using Org.BouncyCastle.Math.EC.Rfc8032;

namespace MouseBridge.Windows;

internal static class RegressionTests
{
    internal static bool DpiPages()
    {
        List<byte> bytes = [];
        return HidppProtocol.AppendPage(bytes, [0, 1, 144, 0xE0, 100, 0x55], out bool done) && !done &&
               HidppProtocol.AppendPage(bytes, [0, 15, 160, 0, 0], out done) && done &&
               HidppProtocol.DecodeDpiList(bytes.ToArray()).Count == 37 &&
               !HidppProtocol.AppendPage(bytes, [1, 1, 144], out _);
    }

    private sealed class Device : MemoryStream
    {
        private readonly Channel<byte[]> _reports = Channel.CreateUnbounded<byte[]>();
        public List<byte> Functions { get; } = [];
        public override ValueTask WriteAsync(ReadOnlyMemory<byte> buffer, CancellationToken token = default)
        {
            byte[] frame = buffer.ToArray();
            Functions.Add(frame[3]);
            if (frame[3] == 0x2A)
            {
                // An unrelated device replies first. The real device stayed at 800 DPI.
                var other = HidppProtocol.BuildRequest(7, 2, [0, 3, 232], 20);
                other[1] = 1;
                _reports.Writer.TryWrite(other);
                frame[5] = 3;
                frame[6] = 32;
            }
            _reports.Writer.TryWrite(frame);
            return ValueTask.CompletedTask;
        }

        public override async ValueTask<int> ReadAsync(Memory<byte> buffer, CancellationToken token = default)
        {
            var report = await _reports.Reader.ReadAsync(token);
            report.CopyTo(buffer);
            return report.Length;
        }
    }

    internal static async Task<bool> DpiReadback()
    {
        Device device = new();
        await using HidppSession session = new(device, 20, 20, DiagnosticLog.Shared);
        session.Start();
        using CancellationTokenSource timeout = new(TimeSpan.FromSeconds(4));
        int? actual = await HidppController.ApplyDpiAsync(session, 7, 1000, timeout.Token);
        return actual == 800 && device.Functions.SequenceEqual(new byte[] { 0x3A, 0x2A });
    }

    internal static bool Schedule()
    {
        var now = DateTime.UtcNow;
        return UpdateChecker.Due(now, now.AddDays(-1)) && !UpdateChecker.Due(now, now.AddHours(-23))
            && UpdateChecker.Due(now, now.AddHours(1)) && new AppConfig().AutomaticUpdates;
    }

    internal static bool SignedUpdate()
    {
        byte[] seed = RandomNumberGenerator.GetBytes(32);
        byte[] key = new byte[32];
        Ed25519.GeneratePublicKey(seed, 0, key, 0);
        string publicKey = Convert.ToBase64String(key);
        WindowsUpdate Signed(string version, byte[] package)
        {
            var item = new WindowsUpdate(version, Convert.ToHexString(SHA256.HashData(package)), "");
            byte[] data = item.SignedBytes();
            byte[] signature = new byte[64];
            Ed25519.Sign(seed, 0, data, 0, data.Length, signature, 0);
            return item with { Signature = Convert.ToBase64String(signature) };
        }
        WindowsUpdate Parse(WindowsUpdate item) => WindowsUpdate.Parse(JsonSerializer.SerializeToUtf8Bytes(item), publicKey);
        static bool Rejects(Action action)
        {
            try { action(); return false; } catch (InvalidDataException) { return true; }
        }
        using MemoryStream stream = new();
        using (ZipArchive archive = new(stream, ZipArchiveMode.Create, true))
        {
            archive.CreateEntry("../ignored");
            using var entry = archive.CreateEntry($"MouseBridge-v99.0.0{WindowsUpdate.Flavor}-win-x64/MouseBridge.exe").Open();
            entry.WriteByte(42);
        }
        byte[] bytes = stream.ToArray();
        WindowsUpdate update = Parse(Signed("99.0.0", bytes));
        if (!update.IsNewer || Parse(Signed("0.0.1", bytes)).IsNewer ||
            Parse(Signed(WindowsUpdate.Current.ToString(3), bytes)).IsNewer ||
            !Rejects(() => Parse(update with { Version = "99.0.1" })) ||
            !Rejects(() => WindowsUpdate.Parse(JsonSerializer.SerializeToUtf8Bytes(update))) ||
            !Rejects(() => update.Verify([1, 2, 3]))) return false;

        var folder = Directory.CreateTempSubdirectory("MouseBridge-update-test");
        try
        {
            string target = Path.Combine(folder.FullName, "target");
            string next = Path.Combine(folder.FullName, "next");
            string backup = Path.Combine(folder.FullName, "backup");
            File.WriteAllText(target, "old");
            update.ExtractProgram(bytes, next);
            try { UpdateInstaller.Replace(target, next, backup, () => throw new IOException("Test restart failure")); }
            catch (IOException) { }
            if (File.ReadAllText(target) != "old" || File.Exists(backup)) return false;
            update.ExtractProgram(bytes, next);
            UpdateInstaller.Replace(target, next, backup, () => { });
            return File.ReadAllBytes(target) is [42] && !File.Exists(backup);
        }
        finally { folder.Delete(true); }
    }
}
