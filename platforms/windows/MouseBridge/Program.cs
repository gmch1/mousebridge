// SPDX-License-Identifier: GPL-3.0-or-later

namespace MouseBridge.Windows;

internal static class Program
{
    private const string MutexName = "Local\\MouseBridge.Windows.Singleton";
    private const string ShowEventName = "Local\\MouseBridge.Windows.ShowSettings";

    [STAThread]
    private static int Main(string[] arguments)
    {
        // A GUI executable shows host errors even if .NET cannot load. Keep
        // command output available in terminals and respect redirected handles.
        if (arguments.Length != 0 && arguments[0] is not ("--updated" or "--apply-update") &&
            NativeMethods.GetStdHandle(-11) == 0)
            _ = NativeMethods.AttachConsole(uint.MaxValue);
        if (arguments is ["--self-test"]) return SelfTest.Run();
        if (arguments is ["--apply-update", var helper, var parent] &&
            Guid.TryParseExact(helper, "N", out var id) && int.TryParse(parent, out int pid) && pid > 0)
            return UpdateInstaller.Apply(id, pid);
        Guid? completedUpdate = null;
        if (arguments is ["--updated", var finished] && Guid.TryParseExact(finished, "N", out var updateId))
        {
            completedUpdate = updateId;
            arguments = [];
        }
        if (arguments.Length > 0) return CommandLineInterface.Run(arguments);
        if (!OperatingSystem.IsWindows())
        {
            Console.Error.WriteLine("MouseBridge Windows requires Windows 10 or later.");
            return 1;
        }

        try
        {
            return RunDesktop(completedUpdate);
        }
        catch (Exception exception)
        {
            DiagnosticLog.Shared.Write($"startup failed: {exception}");
            MessageBox.Show($"{Strings.StartupFailed}\n\n{exception.Message}\n\n{DiagnosticLog.Shared.FilePath}",
                Strings.ProductName, MessageBoxButtons.OK, MessageBoxIcon.Error);
            return 1;
        }
    }

    private static int RunDesktop(Guid? completedUpdate)
    {
        Application.SetUnhandledExceptionMode(UnhandledExceptionMode.CatchException);
        ApplicationConfiguration.Initialize();
        Application.ThreadException += (_, eventArgs) =>
        {
            DiagnosticLog.Shared.Write($"unhandled UI exception: {eventArgs.Exception.GetType().Name}: {eventArgs.Exception.Message}");
            MessageBox.Show(eventArgs.Exception.Message, Strings.ProductName, MessageBoxButtons.OK, MessageBoxIcon.Error);
        };
        AppDomain.CurrentDomain.UnhandledException += (_, eventArgs) =>
            DiagnosticLog.Shared.Write($"unhandled exception: {eventArgs.ExceptionObject.GetType().Name}");

        using EventWaitHandle showEvent = new(false, EventResetMode.AutoReset, ShowEventName);
        using EventWaitHandle shown = new(false, EventResetMode.AutoReset, ShowEventName + ".Shown");
        using Mutex mutex = new(true, MutexName, out bool createdNew);
        if (!createdNew)
        {
            shown.Reset();
            showEvent.Set();
            if (shown.WaitOne(TimeSpan.FromSeconds(5))) return 0;
            DiagnosticLog.Shared.Write("No response to show settings request.");
            MessageBox.Show(Strings.NoResponse, Strings.ProductName, MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return 1;
        }

        DiagnosticLog.Shared.Write($"launch version={WindowsUpdate.DisplayVersion} pid={Environment.ProcessId}");
        try
        {
            using MouseBridgeContext context = new(showEvent, shown);
            if (completedUpdate.HasValue) UpdateInstaller.NotifyReady(completedUpdate.Value);
            Application.Run(context);
            return 0;
        }
        finally
        {
            try { mutex.ReleaseMutex(); } catch { }
        }
    }
}
