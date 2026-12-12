// SPDX-License-Identifier: GPL-3.0-or-later

using System.Diagnostics;
using System.Text.Json;

namespace MouseBridge.Windows;

internal static class UpdateInstaller
{
    internal const string App = "MouseBridge.exe";
    private static string Installed => Path.Combine(AppContext.BaseDirectory, App);
    private static string Helper(Guid id) => Path.Combine(AppContext.BaseDirectory, $"MouseBridge-update-{id:N}.exe");

    private static Process Start(string path, params string[] args)
    {
        ProcessStartInfo info = new(path) { UseShellExecute = false, CreateNoWindow = true };
        foreach (string arg in args) info.ArgumentList.Add(arg);
        return Process.Start(info) ?? throw new IOException("Could not start MouseBridge.");
    }

    internal static void Stage(WindowsUpdate update, byte[] archive)
    {
        if (!string.Equals(Environment.ProcessPath, Installed, StringComparison.OrdinalIgnoreCase) ||
            File.Exists(Path.ChangeExtension(Installed, ".dll")))
            throw new InvalidOperationException("Install the single-file Windows ZIP to enable updates.");
        update.Verify(archive);
        Guid id = Guid.NewGuid();
        string helper = Helper(id);
        try
        {
            File.Copy(Installed, helper);
            File.WriteAllBytes(helper + ".json", JsonSerializer.SerializeToUtf8Bytes(update));
            File.WriteAllBytes(helper + ".zip", archive);
            using var process = Start(helper, "--apply-update", id.ToString("N"), Environment.ProcessId.ToString());
        }
        catch
        {
            Clean(id);
            throw;
        }
    }

    internal static int Apply(Guid id, int parentId)
    {
        string helper = Helper(id);
        if (!string.Equals(Environment.ProcessPath, helper, StringComparison.OrdinalIgnoreCase)) return 2;
        bool exited = false;
        try
        {
            try
            {
                using Process parent = Process.GetProcessById(parentId);
                if (!parent.WaitForExit(15000)) throw new TimeoutException("MouseBridge is still running.");
            }
            catch (ArgumentException) { } // The old process may already be gone.
            exited = true;
            WindowsUpdate update = WindowsUpdate.Parse(File.ReadAllBytes(helper + ".json"));
            if (!update.IsNewer) throw new InvalidDataException("Refusing to downgrade MouseBridge.");
            string candidate = helper + ".new.exe";
            update.ExtractProgram(File.ReadAllBytes(helper + ".zip"), candidate);
            if (FileVersionInfo.GetVersionInfo(candidate).FileVersion != update.Version + ".0")
                throw new InvalidDataException("Update version does not match the application.");
            using (var check = Start(candidate, "--self-test"))
            {
                if (!check.WaitForExit(30000))
                {
                    check.Kill();
                    throw new TimeoutException("Updated application self-test timed out.");
                }
                if (check.ExitCode != 0) throw new InvalidDataException("Updated application failed its self-test.");
            }
            Replace(Installed, candidate, helper + ".bak", () => Restart(id, verifyStartup: true));
            return 0;
        }
        catch (Exception e)
        {
            DiagnosticLog.Shared.Write($"Windows installation failed: {e.Message}");
            MessageBox.Show(e.Message, Strings.UpdateFailed, MessageBoxButtons.OK, MessageBoxIcon.Error);
            if (exited)
            {
                try { Restart(id); } catch (Exception restart) { DiagnosticLog.Shared.Write(restart.Message); }
            }
            return 1;
        }
    }

    internal static void Replace(string target, string candidate, string backup, Action start)
    {
        File.Replace(candidate, target, backup);
        try { start(); }
        catch
        {
            File.Replace(backup, target, null);
            throw;
        }
        try { File.Delete(backup); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
    }

    private static string ReadyEvent(Guid id) => $@"Local\MouseBridge.Ready.{id:N}";

    private static void Restart(Guid id, bool verifyStartup = false)
    {
        using EventWaitHandle ready = new(false, EventResetMode.ManualReset, ReadyEvent(id));
        using var process = Start(Installed, "--updated", id.ToString("N"));
        if (!verifyStartup) return;
        // Keep the backup until WinForms has constructed the new tray context.
        for (int i = 0; i < 150; i++)
        {
            if (ready.WaitOne(100)) return;
            if (process.HasExited) throw new IOException("The updated application exited during startup.");
        }
        if (!process.HasExited)
        {
            process.Kill();
            process.WaitForExit(5000);
        }
        throw new TimeoutException("The updated application did not start in time.");
    }

    internal static void NotifyReady(Guid id)
    {
        if (EventWaitHandle.TryOpenExisting(ReadyEvent(id), out var ready))
        {
            using (ready) ready.Set();
        }
        _ = Task.Run(async () =>
        {
            for (int attempt = 0; attempt < 20; attempt++)
            {
                await Task.Delay(500);
                Clean(id);
                if (!File.Exists(Helper(id))) return;
            }
        });
    }

    internal static void Clean(Guid id)
    {
        string helper = Helper(id);
        foreach (string suffix in new[] { ".zip", ".json", ".new.exe", "" })
        {
            try { File.Delete(helper + suffix); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        }
    }
}
