param([Parameter(Mandatory=$true)][string]$Zip, [switch]$TestTyping)
$ErrorActionPreference = "Stop"
# Exercise the shipped EXE with a disposable profile. TestTyping additionally
# uses a dedicated foreground edit control. Neither test writes to the clipboard.
Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class TypeClipboardSmoke {
    delegate bool EnumProc(IntPtr hwnd, IntPtr param);
    [DllImport("user32")] static extern bool EnumWindows(EnumProc proc, IntPtr param);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
    [DllImport("user32")] public static extern IntPtr GetDlgItem(IntPtr hwnd, int id);
    [DllImport("user32")] static extern int GetWindowLongW(IntPtr hwnd, int index);
    public static bool Shown(IntPtr window, int id) {
        // The parent is hidden in CI. Check the child's own WS_VISIBLE flag.
        return (GetWindowLongW(GetDlgItem(window,id),-16) & 0x10000000) != 0;
    }
    [DllImport("user32")] public static extern bool PostMessage(IntPtr hwnd, int msg, IntPtr wp, IntPtr lp);
    [DllImport("user32")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32")] public static extern short GetAsyncKeyState(int key);
    [DllImport("user32", CharSet=CharSet.Unicode, EntryPoint="SendMessageTimeoutW")] static extern IntPtr SetTextTimeout(IntPtr hwnd, uint msg, IntPtr wp, string text, int flags, int timeout, out IntPtr result);
    public static void SetText(IntPtr hwnd, string text) {
        IntPtr result;
        if (SetTextTimeout(hwnd,12,IntPtr.Zero,text,2,2000,out result)==IntPtr.Zero) throw new Exception("Could not set test text");
    }
    [DllImport("user32", CharSet=CharSet.Unicode, SetLastError=true)] static extern IntPtr SendMessageTimeout(IntPtr hwnd, int msg, IntPtr wp, StringBuilder lp, int flags, int timeout, out IntPtr result);
    public static string Text(IntPtr hwnd) {
        var buf = new StringBuilder(128); IntPtr result;
        if (SendMessageTimeout(hwnd, 13, (IntPtr)buf.Capacity, buf, 2, 1500, out result)==IntPtr.Zero)
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error(), "Could not read dialog control");
        return buf.ToString();
    }
    public static IntPtr MainWindow(int pid) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, p) => { int owner; GetWindowThreadProcessId(h,out owner);
            if (owner == pid && GetDlgItem(h,101) != IntPtr.Zero) {found=h;return false;}return true; }, IntPtr.Zero);
        return found;
    }
}
'@
function Wait-Until([scriptblock]$Condition, [string]$Name) {
    $deadline = [DateTime]::UtcNow.AddSeconds(8)
    do {
        if (& $Condition) { return }
        Start-Sleep -Milliseconds 40
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Timed out waiting for $Name"
}

$base = [IO.Path]::GetFullPath([IO.Path]::GetTempPath()).TrimEnd('\')
$work = [IO.Path]::GetFullPath((Join-Path $base ("TypeClipboard-smoke-" + [Guid]::NewGuid())))
$local = $env:LOCALAPPDATA
$roaming = $env:APPDATA
$child = $null
try {
    Expand-Archive -LiteralPath $Zip -DestinationPath $work
    $files = @(Get-ChildItem -LiteralPath $work -Recurse -File)
    if ($files.Count -ne 1 -or $files[0].Name -ne 'TypeClipboard.exe') { throw "Unexpected archive contents" }
    $env:LOCALAPPDATA = Join-Path $work 'local'
    $env:APPDATA = Join-Path $work 'roaming'
    $dir = Join-Path $env:LOCALAPPDATA 'TypeClipboard'
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    $settings = Join-Path $dir 'settings.json'
    '{"EmergencyShortcutEnabled":false,"TypeShortcutId":"disabled","StopShortcutId":"disabled","SaveTypeHistory":false}' | Set-Content -Encoding UTF8 -LiteralPath $settings
    $start = [Diagnostics.ProcessStartInfo]::new($files[0].FullName)
    $start.UseShellExecute = $false
    $start.WindowStyle = 'Hidden'
    $child = [Diagnostics.Process]::Start($start)
    Wait-Until { [TypeClipboardSmoke]::MainWindow($child.Id) -ne [IntPtr]::Zero } 'packaged main window (close any other Type Clipboard instance before running this test)'
    $window = [TypeClipboardSmoke]::MainWindow($child.Id)
    Wait-Until {
        $shortcut = [TypeClipboardSmoke]::GetDlgItem($window,112)
        $shortcut -ne [IntPtr]::Zero -and [TypeClipboardSmoke]::Text($shortcut) -like '*Disabled*'
    } 'initialized dialog and migrated shortcut'
    [void][TypeClipboardSmoke]::PostMessage([TypeClipboardSmoke]::GetDlgItem($window,114),245,[IntPtr]::Zero,[IntPtr]::Zero)
    Wait-Until { [TypeClipboardSmoke]::Shown($window,145) -and ![TypeClipboardSmoke]::Shown($window,121) } 'empty history'
    [void][TypeClipboardSmoke]::PostMessage([TypeClipboardSmoke]::GetDlgItem($window,127),245,[IntPtr]::Zero,[IntPtr]::Zero)
    Wait-Until { [TypeClipboardSmoke]::Shown($window,115) -and ![TypeClipboardSmoke]::Shown($window,120) } 'history settings'
    [void][TypeClipboardSmoke]::PostMessage([TypeClipboardSmoke]::GetDlgItem($window,137),245,[IntPtr]::Zero,[IntPtr]::Zero)
    Wait-Until { ![TypeClipboardSmoke]::Shown($window,136) -and [TypeClipboardSmoke]::Shown($window,101) } 'return to editor'
    # BM_CLICK on the remote-mode checkbox exercises native notification routing and persistence.
    [void][TypeClipboardSmoke]::PostMessage([TypeClipboardSmoke]::GetDlgItem($window,107),245,[IntPtr]::Zero,[IntPtr]::Zero)
    Wait-Until { (Get-Content -Raw -LiteralPath $settings | ConvertFrom-Json).RemoteCompatibility } 'settings save'
    if ([TypeClipboardSmoke]::Text([TypeClipboardSmoke]::GetDlgItem($window,146)) -notlike '*1500*50*') { throw 'Missing RDP delay hint' }
    if ($TestTyping) {
        Add-Type -AssemblyName System.Windows.Forms
        $previous = [TypeClipboardSmoke]::GetForegroundWindow()
        $receiver = [Windows.Forms.Form]::new()
        $receiver.Text = "Type Clipboard input test"
        $field = [Windows.Forms.TextBox]::new()
        $field.Multiline = $true
        $field.Dock = 'Fill'
        $receiver.Controls.Add($field)
        try {
            $receiver.Show()
            $receiver.Activate()
            [void]$field.Focus()
            [Windows.Forms.Application]::DoEvents()
            if ([TypeClipboardSmoke]::GetForegroundWindow() -ne $receiver.Handle -or !$field.Focused) { throw "Test field did not receive foreground focus" }
            foreach ($key in 16,17,18,91,92) {
                if ([TypeClipboardSmoke]::GetAsyncKeyState($key) -lt 0) { throw "Modifier held during desktop test" }
            }
            # Record the exact receiver as the Type button's target. The normal
            # delivery path checks its window, process, thread and field each time.
            [void][TypeClipboardSmoke]::PostMessage($window,6,[IntPtr]1,$receiver.Handle)
            $preview = [TypeClipboardSmoke]::GetDlgItem($window,101)
            [TypeClipboardSmoke]::SetText([TypeClipboardSmoke]::GetDlgItem($window,108),'30')
            [void][TypeClipboardSmoke]::PostMessage([TypeClipboardSmoke]::GetDlgItem($window,105),245,[IntPtr]::Zero,[IntPtr]::Zero)
            $deliveryErrors = [Collections.Generic.List[string]]::new()
            foreach ($mode in 'remote','unicode') {
                if ($mode -eq 'unicode') {
                    [void][TypeClipboardSmoke]::PostMessage([TypeClipboardSmoke]::GetDlgItem($window,107),245,[IntPtr]::Zero,[IntPtr]::Zero)
                    Wait-Until { !(Get-Content -Raw -LiteralPath $settings | ConvertFrom-Json).RemoteCompatibility } 'Unicode mode'
                }
                $expected = if ($mode -eq 'remote') { '123' } else { "A" + [char]0x4e2d + [char]::ConvertFromUtf32(0x1f600) }
                $field.Clear()
                [TypeClipboardSmoke]::SetText($preview,$expected)
                # A settings button may have taken focus in the packaged dialog.
                # Re-select our receiver only when one of the two test windows owns focus.
                if ([TypeClipboardSmoke]::GetForegroundWindow() -eq $window) {
                    $receiver.Activate()
                    [void]$field.Focus()
                    [Windows.Forms.Application]::DoEvents()
                }
                if ([TypeClipboardSmoke]::GetForegroundWindow() -ne $receiver.Handle) {
                    $deliveryErrors.Add("$mode input test stopped because the foreground target changed")
                    break
                }
                [void][TypeClipboardSmoke]::PostMessage([TypeClipboardSmoke]::GetDlgItem($window,103),245,[IntPtr]::Zero,[IntPtr]::Zero)
                try {
                    Wait-Until { [Windows.Forms.Application]::DoEvents(); $field.Text -ceq $expected } "$mode text delivery"
                } catch {
                    $status = [TypeClipboardSmoke]::Text([TypeClipboardSmoke]::GetDlgItem($window,117))
                    $deliveryErrors.Add("$mode input test received $($field.TextLength) of $($expected.Length) UTF-16 units. App status: $status")
                    continue
                }
                Wait-Until { [Windows.Forms.Application]::DoEvents(); [TypeClipboardSmoke]::Text([TypeClipboardSmoke]::GetDlgItem($window,117)) -like '*Input sent*' } "$mode completion"
            }
            if ($deliveryErrors.Count) { throw ($deliveryErrors -join [Environment]::NewLine) }
            "PASS real scan-code and Unicode input received by the designated text field"
        } finally {
            if ([TypeClipboardSmoke]::GetForegroundWindow() -eq $receiver.Handle -and $previous -ne [IntPtr]::Zero) {
                [void][TypeClipboardSmoke]::SetForegroundWindow($previous)
            }
            $receiver.Dispose()
        }
    }
    [void][TypeClipboardSmoke]::PostMessage($window,16,[IntPtr]::Zero,[IntPtr]::Zero)
    if (!$child.WaitForExit(5000) -or $child.ExitCode -ne 0) { throw "Packaged app did not close cleanly" }
    if (Test-Path -LiteralPath (Join-Path $env:APPDATA 'TypeClipboard\type-history.json')) { throw "Unexpected history recording" }
    "PASS packaged EXE, native dialog, legacy settings, settings save, clean shutdown and history opt-out"
} finally {
    $env:LOCALAPPDATA = $local
    $env:APPDATA = $roaming
    if ($null -ne $child -and !$child.HasExited) { $child.Kill(); $child.WaitForExit() }
    if ((Split-Path -Parent $work) -eq $base -and (Split-Path -Leaf $work) -like 'TypeClipboard-smoke-*' -and (Test-Path -LiteralPath $work)) {
        Remove-Item -LiteralPath $work -Recurse -Force
    }
}

