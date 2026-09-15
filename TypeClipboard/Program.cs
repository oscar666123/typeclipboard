namespace TypeClipboard;

internal static class Program
{
    [STAThread]
    private static void Main()
    {
        string userId = System.Security.Principal.WindowsIdentity.GetCurrent().User!.Value;
        using Mutex instanceMutex = new(true, $@"Global\TypeClipboard-{userId}", out bool createdNew);
        if (!createdNew)
        {
            MessageBox.Show("Type Clipboard is already running for this user.", "Type Clipboard");
            return;
        }
        try
        {
            ApplicationConfiguration.Initialize();
            Application.Run(new MainForm());
        }
        finally
        {
            instanceMutex.ReleaseMutex();
        }
    }
}
