// SPDX-License-Identifier: GPL-3.0-or-later

namespace MouseBridge.Windows;

internal static class Program
{
    private const string MutexName = "Local\\MouseBridge.Windows.Singleton";
    private const string ShowEventName = "Local\\MouseBridge.Windows.ShowSettings";

    [STAThread]
    private static int Main(string[] arguments)
    {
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

        if (NativeMethods.GetConsoleWindow() != 0) _ = NativeMethods.FreeConsole();
        ApplicationConfiguration.Initialize();
        Application.SetUnhandledExceptionMode(UnhandledExceptionMode.CatchException);
        Application.ThreadException += (_, eventArgs) =>
        {
            DiagnosticLog.Shared.Write($"unhandled UI exception: {eventArgs.Exception.GetType().Name}: {eventArgs.Exception.Message}");
            MessageBox.Show(eventArgs.Exception.Message, Strings.ProductName, MessageBoxButtons.OK, MessageBoxIcon.Error);
        };
        AppDomain.CurrentDomain.UnhandledException += (_, eventArgs) =>
            DiagnosticLog.Shared.Write($"unhandled exception: {eventArgs.ExceptionObject.GetType().Name}");

        using EventWaitHandle showEvent = new(false, EventResetMode.AutoReset, ShowEventName);
        using Mutex mutex = new(true, MutexName, out bool createdNew);
        if (!createdNew)
        {
            showEvent.Set();
            return 0;
        }

        DiagnosticLog.Shared.Write($"launch version={WindowsUpdate.DisplayVersion} pid={Environment.ProcessId}");
        try
        {
            using MouseBridgeContext context = new(showEvent);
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
