# Shared by the desktop tests that drive the Settings window. Dot-source it; it is not run
# by itself. The window is drawn by the app, so it is read through UI Automation names and
# used with real keys and clicks. Its text fields are standard edit controls, which the UI
# Automation client of PowerShell sees as panes named by their text: they are found by
# their accessible name, reached with Tab and read with WM_GETTEXT.
#
# Works in Windows PowerShell 5.1 and in PowerShell 7, so the C# here stays C# 5.
# Every $Window is a window handle, or an object with the handle in .Handle.
Add-Type -AssemblyName System.Drawing, System.Windows.Forms, UIAutomationClient, UIAutomationTypes
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class SettingsUi {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct Mouse { public int X, Y; public uint Data, Flags, Time; public IntPtr Extra; }
    [StructLayout(LayoutKind.Sequential)] public struct Keyboard { public ushort Key, Scan; public uint Flags, Time; public IntPtr Extra; }
    [StructLayout(LayoutKind.Explicit)] public struct Union { [FieldOffset(0)] public Mouse Mouse; [FieldOffset(0)] public Keyboard Keyboard; }
    [StructLayout(LayoutKind.Sequential)] public struct Input { public uint Type; public Union Value; }
    delegate bool EnumProc(IntPtr window, IntPtr parameter);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr parameter);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr window);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowTextW(IntPtr window, StringBuilder text, int count);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr window, StringBuilder text, int count);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string kind, string title);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string kind, string title);
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr dialog, int id);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr window, IntPtr dc, uint flags);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint message, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageW(IntPtr window, uint message, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll", CharSet=CharSet.Unicode, EntryPoint="SendMessageW")] static extern IntPtr TextMessage(IntPtr window, uint message, IntPtr count, StringBuilder text);
    [DllImport("user32.dll", SetLastError=true)] static extern uint SendInput(uint count, Input[] inputs, int size);
    [DllImport("user32.dll")] static extern bool OpenClipboard(IntPtr owner);
    [DllImport("user32.dll")] static extern bool EmptyClipboard();
    [DllImport("user32.dll")] static extern bool CloseClipboard();

    // The first visible window of the process that matches, or zero.
    static IntPtr Visible(int process, Predicate<IntPtr> matches) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((window, parameter) => {
            uint owner; GetWindowThreadProcessId(window, out owner);
            if (owner != (uint)process || !IsWindowVisible(window) || !matches(window)) return true;
            found = window; return false;
        }, IntPtr.Zero);
        return found;
    }
    static string Kind(IntPtr window) {
        var name = new StringBuilder(256); GetClassNameW(window, name, name.Capacity); return name.ToString();
    }
    // The process' visible Settings window, found by title. A visible overlay can be
    // the process' MainWindowHandle, so that property cannot identify Settings.
    public static IntPtr Settings(int process) {
        return Visible(process, window => {
            var title = new StringBuilder(256); GetWindowTextW(window, title, title.Capacity);
            return title.ToString() == "ElevenClock-rs Settings";
        });
    }
    public static IntPtr WindowOfClass(int process, string kind) { return Visible(process, window => Kind(window) == kind); }
    // A visible dialog box of the process: the color dialog or a message box.
    public static IntPtr Dialog(int process) { return WindowOfClass(process, "#32770"); }
    public static IntPtr Clock(int process) { return WindowOfClass(process, "ElevenClock-rs.Overlay"); }
    public static string Text(IntPtr control) { // WM_GETTEXT
        var text = new StringBuilder(16384); TextMessage(control, 0x000D, (IntPtr)text.Capacity, text);
        return text.ToString().Replace("\r\n", "\n");
    }
    public static void SetText(IntPtr window, string text) { TextMessage(window, 0x000C, IntPtr.Zero, new StringBuilder(text)); }

    // The name a screen reader takes for a standard control. Through IDispatch, so
    // that no assembly has to be named.
    [DllImport("oleacc.dll")] static extern int AccessibleObjectFromWindow(IntPtr window, uint id, ref Guid iid, [MarshalAs(UnmanagedType.IDispatch)] out object accessible);
    public static string Name(IntPtr window) {
        var iid = new Guid("618736E0-3C3D-11CF-810C-00AA00389B71");
        object accessible;
        Marshal.ThrowExceptionForHR(AccessibleObjectFromWindow(window, 0xfffffffc, ref iid, out accessible));
        return (string)accessible.GetType().InvokeMember("accName", System.Reflection.BindingFlags.GetProperty, null, accessible, new object[] { 0 });
    }

    static void Send(Input input) {
        if (SendInput(1, new [] { input }, Marshal.SizeOf(typeof(Input))) != 1)
            throw new InvalidOperationException("Input injection failed: " + Marshal.GetLastWin32Error());
    }
    public static void Key(ushort key, bool down) {
        // Arrows, Home, End and the page keys are extended keys.
        uint flags = (key >= 0x21 && key <= 0x28) ? 1u : 0u;
        if (!down) flags |= 2;
        var input = new Input { Type = 1 };
        input.Value.Keyboard = new Keyboard { Key = key, Flags = flags };
        Send(input);
    }
    public static void Character(char value) {
        foreach (uint flags in new uint[] { 4, 6 }) {
            var input = new Input { Type = 1 };
            input.Value.Keyboard = new Keyboard { Scan = value, Flags = flags };
            Send(input);
        }
    }
    public static void Click() {
        var input = new Input();
        input.Value.Mouse = new Mouse { Flags = 2 };
        Send(input);
        System.Threading.Thread.Sleep(40);
        input.Value.Mouse = new Mouse { Flags = 4 };
        Send(input);
    }
    // Windows PowerShell 5.1 Set-Clipboard rejects both null and empty strings.
    public static void ClearClipboard() {
        var deadline = DateTime.UtcNow.AddSeconds(3);
        while (!OpenClipboard(IntPtr.Zero)) {
            if (DateTime.UtcNow >= deadline) throw new InvalidOperationException("Clipboard unavailable for restoration");
            System.Threading.Thread.Sleep(20);
        }
        try { if (!EmptyClipboard()) throw new InvalidOperationException("Could not restore empty clipboard"); }
        finally { CloseClipboard(); }
    }

    // What the window announces to a screen reader (a UI Automation live region change).
    // The parameter types are the base types, so that no UI Automation assembly is needed
    // to compile this.
    static int announcements;
    public static void Announced(object sender, EventArgs change) { System.Threading.Interlocked.Increment(ref announcements); }
    public static int Announcements { get { return System.Threading.Volatile.Read(ref announcements); } }
}
'@
[SettingsUi]::SetThreadDpiAwarenessContext([IntPtr](-4)) | Out-Null

function Wait-Ui([scriptblock]$Condition, [string]$What, [int]$Seconds = 10) {
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    while (!(& $Condition)) {
        if ([DateTime]::UtcNow -ge $deadline) { throw "Timed out waiting for $What" }
        Start-Sleep -Milliseconds 100
    }
}
function Get-Handle($Window) { if ($Window -is [IntPtr]) { $Window } else { $Window.Handle } }
function Get-Rect($Window) {
    $rect = New-Object SettingsUi+Rect
    if (![SettingsUi]::GetWindowRect((Get-Handle $Window), [ref]$rect)) { throw 'The window has no rectangle' }
    $rect
}

# 'Alt+A', 'Ctrl+Tab', 'Shift+Tab' or one key; a letter or digit is its own name.
$settingsKeys = @{ Tab = 0x09; Enter = 0x0D; Shift = 0x10; Ctrl = 0x11; Alt = 0x12; Escape = 0x1B; Space = 0x20; PageUp = 0x21; PageDown = 0x22; End = 0x23; Home = 0x24; Left = 0x25; Up = 0x26; Right = 0x27; Down = 0x28 }
function Press([string]$Chord) {
    $keys = @($Chord -split '\+' | ForEach-Object {
            if ($_.Length -eq 1) { [uint16][char]$_.ToUpperInvariant() }
            elseif ($settingsKeys.ContainsKey($_)) { [uint16]$settingsKeys[$_] }
            else { throw "No key named '$_'" }
        })
    foreach ($key in $keys) { [SettingsUi]::Key($key, $true) }
    [array]::Reverse($keys)
    foreach ($key in $keys) { [SettingsUi]::Key($key, $false) }
    Start-Sleep -Milliseconds 150
}
function Type-Text([string]$Text) {
    foreach ($character in $Text.ToCharArray()) { [SettingsUi]::Character($character) }
    Start-Sleep -Milliseconds 300
}

# Windows may keep the Start menu or another app in front of a window that opens;
# a click on the title bar then brings it there, as a user would.
function Show-InFront($Window) {
    $handle = Get-Handle $Window
    foreach ($attempt in 1..5) {
        if ([SettingsUi]::GetForegroundWindow() -eq $handle) { return }
        [SettingsUi]::SetForegroundWindow($handle) | Out-Null
        Start-Sleep -Milliseconds 300
        if ([SettingsUi]::GetForegroundWindow() -eq $handle) { return }
        $r = Get-Rect $handle
        [SettingsUi]::SetCursorPos([int]($r.Left + ($r.Right - $r.Left) * 0.6), $r.Top + 16) | Out-Null
        [SettingsUi]::Click()
        Start-Sleep -Milliseconds 500
    }
    if ([SettingsUi]::GetForegroundWindow() -ne $handle) { throw 'The Settings window does not come to the front' }
}

# The visible Settings window of a process, once there is one.
function Wait-Settings([Diagnostics.Process]$Process, [int]$Seconds = 20) {
    Wait-Ui {
        $Process.Refresh()
        if ($Process.HasExited) { throw "The app exited with $($Process.ExitCode) before Settings opened" }
        [SettingsUi]::Settings($Process.Id) -ne [IntPtr]::Zero
    } 'the Settings window' $Seconds
    # The first frame and the automation tree follow the window.
    Start-Sleep -Milliseconds 700
    [SettingsUi]::Settings($Process.Id)
}

function Get-Elements($Window) {
    $root = [Windows.Automation.AutomationElement]::FromHandle((Get-Handle $Window))
    # The search fails as a whole when an element goes away during it, as after a click.
    for ($attempt = 1; ; $attempt++) {
        try { return @($root.FindAll([Windows.Automation.TreeScope]::Descendants, [Windows.Automation.Condition]::TrueCondition)) }
        catch {
            if ($attempt -eq 3) { throw }
            Write-Host "Reading the Settings window again, because: $_"
            Start-Sleep -Milliseconds 200
        }
    }
}
function Find-Element($Window, [string]$Name) {
    # A control rather than the label that shares its name.
    Get-Elements $Window | Where-Object { $_.Current.Name -eq $Name } |
        Sort-Object { -not $_.Current.IsKeyboardFocusable }, { $_.Current.ControlType -eq [Windows.Automation.ControlType]::Text } |
        Select-Object -First 1
}
function Get-Element($Window, [string]$Name) {
    $found = Find-Element $Window $Name
    if (!$found) { throw "No element named '$Name'; there are: $(@(Get-Elements $Window | ForEach-Object { $_.Current.Name }) -join ' | ')" }
    $found
}
# The names of the elements that match: the messages and the status line are elements.
function Find-Text($Window, [string]$Pattern) {
    @(Get-Elements $Window | ForEach-Object { $_.Current.Name } | Where-Object { $_ -like $Pattern })
}
function Wait-Text($Window, [string]$Pattern, [string]$What) {
    try { Wait-Ui { @(Find-Text $Window $Pattern).Count -gt 0 } $What }
    catch { throw "$_; the window says: $(@(Get-Elements $Window | ForEach-Object { $_.Current.Name }) -join ' | ')" }
}
function Test-Enabled($Window, [string]$Name) { (Get-Element $Window $Name).Current.IsEnabled }
# Whether a switch or check box is on.
function Test-On($Window, [string]$Name) {
    (Get-Element $Window $Name).GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Current.ToggleState -eq [Windows.Automation.ToggleState]::On
}
function Test-Selected($Window, [string]$Name) {
    (Get-Element $Window $Name).GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Current.IsSelected
}
# What a drop-down shows.
function Get-Value($Window, [string]$Name) {
    (Get-Element $Window $Name).GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value
}
# The name of the first color swatch, which also says the color.
function Get-SwatchName($Window, [string]$Which = '*') {
    Find-Text $Window "Choose the $Which color, now #*" | Select-Object -First 1
}
function Click-Element($Window, [string]$Name) {
    Show-InFront $Window
    $element = Get-Element $Window $Name
    if ($element.Current.IsKeyboardFocusable -and !$element.Current.HasKeyboardFocus) {
        # Also scrolls it into view.
        $element.SetFocus()
        Start-Sleep -Milliseconds 200
        $element = Get-Element $Window $Name
    }
    $bounds = $element.Current.BoundingRectangle
    if ($element.Current.IsOffscreen -or $bounds.Width -le 0) { throw "'$Name' is not on the screen" }
    [SettingsUi]::SetCursorPos([int]($bounds.Left + $bounds.Width / 2), [int]($bounds.Top + $bounds.Height / 2)) | Out-Null
    [SettingsUi]::Click()
    Start-Sleep -Milliseconds 400
}
# Clock, Position, Calendar, General or Support.
function Show-Page($Window, [string]$Page) {
    Click-Element $Window $Page
    Wait-Ui { Test-Selected $Window $Page } "the $Page page"
}
# The entries of an open drop-down list.
function Get-Entries($Window) {
    @(Get-Elements $Window | Where-Object { $_.Current.ControlType -eq [Windows.Automation.ControlType]::ListItem } | ForEach-Object { $_.Current.Name })
}
# Choose an entry of a drop-down by its name, with the keyboard.
function Select-Entry($Window, [string]$Name, [string]$Entry) {
    Click-Element $Window $Name
    Wait-Ui { @(Get-Entries $Window).Count -gt 0 } "the list of $Name"
    $entries = @(Get-Entries $Window)
    $at = [array]::IndexOf($entries, $Entry)
    if ($at -lt 0) { Press 'Escape'; throw "'$Name' offers no '$Entry': $($entries -join ' | ')" }
    Press 'Home'
    for ($step = 0; $step -lt $at; $step++) { Press 'Down' }
    Press 'Enter'
}

# UI Automation in PowerShell gives a standard text field its text for a name; the
# name that screen readers use comes from its label.
function Get-Focused {
    $focused = [Windows.Automation.AutomationElement]::FocusedElement.Current
    if ($focused.ClassName -eq 'Edit') { return [SettingsUi]::Name([IntPtr]$focused.NativeWindowHandle) }
    $focused.Name
}
# Tab round the page once: the name of every stop.
function Get-TabOrder {
    $order = @()
    foreach ($step in 1..45) {
        Press 'Tab'
        $focused = Get-Focused
        if ($order -contains $focused) { break }
        $order += $focused
    }
    $order
}
function Get-Edit($Window, [string]$Name) {
    $edit = [IntPtr]::Zero
    while ($true) {
        $edit = [SettingsUi]::FindWindowExW((Get-Handle $Window), $edit, 'Edit', [NullString]::Value)
        if ($edit -eq [IntPtr]::Zero) { throw "No text field named '$Name'" }
        if ([SettingsUi]::Name($edit) -eq $Name) { return $edit }
    }
}
function Get-EditText([IntPtr]$Edit) { [SettingsUi]::Text($Edit) }
# The text of the field with this name, on the page that is shown.
function Get-Field($Window, [string]$Name) { [SettingsUi]::Text((Get-Edit $Window $Name)) }
function Click-Edit($Window, [string]$Name) {
    Show-InFront $Window
    $edit = Get-Edit $Window $Name
    # UI Automation in PowerShell cannot focus a standard text field, so walk to it
    # with Tab, which also scrolls it into view.
    foreach ($step in 0..45) {
        $focused = [Windows.Automation.AutomationElement]::FocusedElement.Current.NativeWindowHandle
        if ([IntPtr]$focused -eq $edit) { break }
        if ($step -eq 45) { throw "Tab does not reach the field '$Name'" }
        Press 'Tab'
    }
    $rect = Get-Rect $edit
    [SettingsUi]::SetCursorPos([int](($rect.Left + $rect.Right) / 2), [int](($rect.Top + $rect.Bottom) / 2)) | Out-Null
    [SettingsUi]::Click()
    Start-Sleep -Milliseconds 300
}
# Replace a field's text by typing. A line break in the text is typed with Enter.
function Set-EditText($Window, [string]$Name, [string]$Text) {
    Click-Edit $Window $Name
    Press 'Ctrl+A'
    $first = $true
    foreach ($line in $Text -split "`n") {
        if (!$first) { Press 'Enter' }
        $first = $false
        Type-Text $line
    }
}

# Counts what the window announces from now on; read [SettingsUi]::Announcements.
function Watch-Announcements($Window) {
    $change = [Windows.Automation.AutomationElementIdentifiers]::LiveRegionChangedEvent
    if (!$change) { throw 'This .NET cannot watch live region changes' }
    $handler = [Delegate]::CreateDelegate([Windows.Automation.AutomationEventHandler], [SettingsUi].GetMethod('Announced'))
    $root = [Windows.Automation.AutomationElement]::FromHandle((Get-Handle $Window))
    [Windows.Automation.Automation]::AddAutomationEventHandler($change, $root, [Windows.Automation.TreeScope]::Subtree, $handler)
}

# A picture of the window itself, whatever is in front of it.
function Save-Window($Window, [string]$Path) {
    Start-Sleep -Milliseconds 300
    $rect = Get-Rect $Window
    $bitmap = New-Object Drawing.Bitmap ($rect.Right - $rect.Left), ($rect.Bottom - $rect.Top)
    try {
        $graphics = [Drawing.Graphics]::FromImage($bitmap)
        try {
            $dc = $graphics.GetHdc()
            try { if (![SettingsUi]::PrintWindow((Get-Handle $Window), $dc, 2)) { throw 'Window capture failed' } }
            finally { $graphics.ReleaseHdc($dc) }
        } finally { $graphics.Dispose() }
        $bitmap.Save($Path, [Drawing.Imaging.ImageFormat]::Png)
    } finally { $bitmap.Dispose() }
}
# Delete the chosen saved clock and answer the question the app asks.
function Remove-SavedClock($Window, [int]$ProcessId, [bool]$Yes) {
    Click-Element $Window 'Delete'
    Wait-Ui { [SettingsUi]::Dialog($ProcessId) -ne [IntPtr]::Zero } 'the question before deleting a saved clock'
    Press $(if ($Yes) { 'Alt+Y' } else { 'Alt+N' })
    Wait-Ui { [SettingsUi]::Dialog($ProcessId) -eq [IntPtr]::Zero } 'the question to close'
    Start-Sleep -Milliseconds 300
}
