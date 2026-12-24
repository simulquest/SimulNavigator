param([string]$BaseUrl = 'http://127.0.0.1:8765', [string]$ExecutablePath = '', [switch]$SkipKeyboard, [switch]$OnlineSearch, [switch]$ApplicationTabs)

# UI Automation pour Slint ; SendInput seulement si la fenêtre de test est au premier plan.
# Un profil WebView2 neuf est utilisé, sans toucher au profil habituel.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing, System.Windows.Forms
Add-Type @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public class SlintToolbarTest {
    public static IntPtr Target;
    public delegate bool EnumProc(IntPtr hwnd, IntPtr data);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint from, uint to, bool attach);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, IntPtr pid);
    [DllImport("user32.dll")] public static extern bool GetGUIThreadInfo(uint thread, ref GUITHREADINFO info);
    [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr hwnd, EnumProc callback, IntPtr data);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr hwnd, StringBuilder text, int max);
    [DllImport("user32.dll")] public static extern uint SendInput(uint count, INPUT[] inputs, int size);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr hwnd, int x, int y, int width, int height, bool repaint);
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left,Top,Right,Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct GUITHREADINFO { public uint Size,Flags; public IntPtr Active,Focus,Capture,MenuOwner,MoveSize,Caret; public RECT CaretRect; }
    [StructLayout(LayoutKind.Sequential)] public struct MOUSEINPUT { public int X,Y; public uint Data,Flags,Time; public UIntPtr Extra; }
    [StructLayout(LayoutKind.Sequential)] public struct KEYBDINPUT { public ushort Key,Scan; public uint Flags,Time; public UIntPtr Extra; }
    [StructLayout(LayoutKind.Explicit)] public struct UNION { [FieldOffset(0)] public MOUSEINPUT Mouse; [FieldOffset(0)] public KEYBDINPUT Key; }
    [StructLayout(LayoutKind.Sequential)] public struct INPUT { public uint Type; public UNION Data; }
    public static void Activate(IntPtr hwnd) {
        uint current=GetCurrentThreadId(), foreground=GetWindowThreadProcessId(GetForegroundWindow(),IntPtr.Zero), target=GetWindowThreadProcessId(hwnd,IntPtr.Zero);
        bool a=current!=foreground && AttachThreadInput(current,foreground,true);
        bool b=current!=target && AttachThreadInput(current,target,true);
        try { BringWindowToTop(hwnd); SetForegroundWindow(hwnd); }
        finally { if (b) AttachThreadInput(current,target,false); if (a) AttachThreadInput(current,foreground,false); }
    }
    public static IntPtr Focus(IntPtr hwnd) {
        var info=new GUITHREADINFO(); info.Size=(uint)Marshal.SizeOf(info);
        if (!GetGUIThreadInfo(GetWindowThreadProcessId(hwnd,IntPtr.Zero),ref info)) throw new Exception("GetGUIThreadInfo failed");
        return info.Focus;
    }
    public static IntPtr Webview(IntPtr hwnd) {
        IntPtr result=IntPtr.Zero;
        EnumChildWindows(hwnd,delegate(IntPtr child,IntPtr data) { var s=new StringBuilder(256); GetClassName(child,s,s.Capacity); if (s.ToString()=="WRY_WEBVIEW") result=child; return true; },IntPtr.Zero);
        return result;
    }
    public static int WebviewCount(IntPtr hwnd) {
        int count=0;
        EnumChildWindows(hwnd,delegate(IntPtr child,IntPtr data) { var s=new StringBuilder(256); GetClassName(child,s,s.Capacity); if (s.ToString()=="WRY_WEBVIEW") count++; return true; },IntPtr.Zero);
        return count;
    }
    static void Send(INPUT[] inputs) {
        if (GetForegroundWindow()!=Target) throw new Exception("La fenêtre de test n'est plus au premier plan : saisie annulée.");
        if (SendInput((uint)inputs.Length,inputs,Marshal.SizeOf(typeof(INPUT)))!=inputs.Length) throw new Exception("SendInput failed");
    }
    public static void Keys(ushort[] keys) {
        var inputs=new INPUT[keys.Length*2];
        for (int i=0;i<keys.Length;i++) {
            inputs[i].Type=1; inputs[i].Data.Key.Key=keys[i];
            inputs[keys.Length+i].Type=1; inputs[keys.Length+i].Data.Key.Key=keys[keys.Length-1-i]; inputs[keys.Length+i].Data.Key.Flags=2;
        }
        Send(inputs);
    }
    public static void TypeText(string text) {
        var inputs=new INPUT[text.Length*2];
        for (int i=0;i<text.Length;i++) {
            inputs[2*i].Type=1; inputs[2*i].Data.Key.Scan=text[i]; inputs[2*i].Data.Key.Flags=4;
            inputs[2*i+1]=inputs[2*i]; inputs[2*i+1].Data.Key.Flags=6;
        }
        Send(inputs);
    }
    public static void ClickPoint(int x, int y) {
        if (GetForegroundWindow()!=Target) throw new Exception("Clic annulé : fenêtre de test inactive.");
        if (!SetCursorPos(x,y)) throw new Exception("SetCursorPos failed");
        var inputs=new INPUT[2]; inputs[0].Data.Mouse.Flags=2; inputs[1].Data.Mouse.Flags=4;
        Send(inputs);
    }
}
'@
$null = [SlintToolbarTest]::SetProcessDpiAwarenessContext([IntPtr](-4))

if (!$ExecutablePath) { $ExecutablePath = Join-Path $PSScriptRoot '..\target\debug\SimulNavigator.exe' }
$info = New-Object System.Diagnostics.ProcessStartInfo
$info.FileName = (Resolve-Path $ExecutablePath).Path
$info.UseShellExecute = $false
$info.CreateNoWindow = $true
$info.EnvironmentVariables['WEBVIEW2_USER_DATA_FOLDER'] = Join-Path 'C:\Windows\Temp\opencode' ('slint-toolbar-test-' + [guid]::NewGuid())
$info.EnvironmentVariables['MINI_NAVIGATOR_DATA_DIR'] = $info.EnvironmentVariables['WEBVIEW2_USER_DATA_FOLDER']
$info.RedirectStandardError = $true
$process = [System.Diagnostics.Process]::Start($info)
$stderr = $process.StandardError.ReadToEndAsync()
$checks = [System.Collections.Generic.List[string]]::new()

function Wait-Check([string]$CheckName, [scriptblock]$Check, [int]$Timeout = 25) {
    $deadline = [DateTime]::UtcNow.AddSeconds($Timeout)
    do {
        $process.Refresh()
        if ($process.HasExited) { throw "Le navigateur a quitté le test : $($stderr.Result)" }
        if (& $Check) { $checks.Add($CheckName); Write-Host "OK : $CheckName"; return }
        Start-Sleep -Milliseconds 120
    } while ([DateTime]::UtcNow -lt $deadline)
    if ($root) {
        $root.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition) | ForEach-Object {
            [PSCustomObject]@{ Name=$_.Current.Name; Bounds=$_.Current.BoundingRectangle.ToString(); Type=$_.Current.ControlType.ProgrammaticName; Focused=$_.Current.HasKeyboardFocus }
        } | ConvertTo-Json -Depth 3 | Set-Content (Join-Path $PSScriptRoot 'slint-toolbar-failure-tree.json') -Encoding UTF8
        Save-Screenshot 'slint-toolbar-failure.png'
    }
    throw "Échec : $CheckName ; titre=$($process.MainWindowTitle)"
}
function Find-Control([string]$Name) {
    $condition = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty, $Name)
    $root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $condition)
}
function Click([string]$Name) {
    $control = Find-Control $Name
    if (!$control -or !$control.Current.IsEnabled) { throw "Contrôle absent ou désactivé : $Name" }
    $pattern = $control.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
    $pattern.Invoke()
}
function Click-Mouse([string]$Name) {
    $control = Find-Control $Name
    if (!$control -or !$control.Current.IsEnabled) { throw "Contrôle absent ou désactivé : $Name" }
    $bounds = $control.Current.BoundingRectangle
    [SlintToolbarTest]::ClickPoint([int]($bounds.X + $bounds.Width / 2),[int]($bounds.Y + $bounds.Height / 2))
}
function Address-Value {
    $address.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value
}
function Set-Value([string]$Name, [string]$Value) {
    (Find-Control $Name).GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($Value)
}
function Get-Value([string]$Name) {
    (Find-Control $Name).GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value
}
function Enter-Address([string]$Text, [switch]$Keyboard) {
    if ($Keyboard) {
        [SlintToolbarTest]::Keys(@(17,76))
        Wait-Check 'Adresse sélectionnée avec Ctrl+L' { $address.Current.HasKeyboardFocus }
        [SlintToolbarTest]::TypeText($Text)
        Wait-Check 'Saisie Unicode dans Slint' { (Address-Value) -eq $Text }
        [SlintToolbarTest]::Keys(@(13))
    } else {
        $address.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($Text)
        Wait-Check 'Adresse définie via accessibilité' { (Address-Value) -eq $Text }
        Click 'Rechercher'
    }
}
function Wait-Page([string]$Name) {
    Wait-Check "Page $Name chargée" { $process.MainWindowTitle -like "Test $Name*" -and $null -ne (Find-Control 'Page chargée') }
}
function Check-Reload([string]$Name, [scriptblock]$Action) {
    $before = [int](Invoke-WebRequest "$BaseUrl/count/b" -UseBasicParsing).Content
    & $Action
    Wait-Check $Name { [int](Invoke-WebRequest "$BaseUrl/count/b" -UseBasicParsing).Content -gt $before }
    Wait-Page 'B'
}
function Check-Bounds {
    $parent = New-Object SlintToolbarTest+RECT
    $child = New-Object SlintToolbarTest+RECT
    $null = [SlintToolbarTest]::GetWindowRect($webview, [ref]$child)
    $null = [SlintToolbarTest]::GetClientRect($window, [ref]$parent)
    $childHeight = $child.Bottom - $child.Top
    $childWidth = $child.Right - $child.Left
    $top = [math]::Round(88 * [SlintToolbarTest]::GetDpiForWindow($window) / 96)
    $childWidth -eq $parent.Right -and $childHeight -eq ($parent.Bottom - $top)
}
function Save-Screenshot([string]$Name, [IntPtr]$CaptureWindow = [IntPtr]::Zero) {
    if ($SkipKeyboard) { return }
    if ($CaptureWindow -eq [IntPtr]::Zero) { $CaptureWindow = $window }
    [SlintToolbarTest]::Activate($CaptureWindow)
    $rect = New-Object SlintToolbarTest+RECT
    $null = [SlintToolbarTest]::GetWindowRect($CaptureWindow,[ref]$rect)
    $bitmap = [System.Drawing.Bitmap]::new($rect.Right-$rect.Left,$rect.Bottom-$rect.Top)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.CopyFromScreen($rect.Left,$rect.Top,0,0,$bitmap.Size)
        $bitmap.Save((Join-Path $PSScriptRoot $Name),[System.Drawing.Imaging.ImageFormat]::Png)
    } finally { $graphics.Dispose(); $bitmap.Dispose() }
}

try {
    # Le binaire debug est un processus console qui crée ensuite sa fenêtre.
    try { $null = $process.WaitForInputIdle(30000) } catch [System.InvalidOperationException] { }
    Wait-Check 'Fenêtre initialisée' { $process.MainWindowHandle -ne 0 -and $process.MainWindowTitle -like 'Accueil*' } -Timeout 90
    $window = $process.MainWindowHandle
    $workArea = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    $null = [SlintToolbarTest]::MoveWindow($window,$workArea.Left+20,$workArea.Top+20,[math]::Min(1200,$workArea.Width-40),[math]::Min(850,$workArea.Height-40),$true)
    $root = [System.Windows.Automation.AutomationElement]::FromHandle($window)
    Wait-Check 'Champ Slint accessible' { $null -ne (Find-Control 'Recherche ou adresse web') }
    $address = Find-Control 'Recherche ou adresse web'
    Wait-Check 'Une seule WebView' { [SlintToolbarTest]::WebviewCount($window) -eq 1 }
    $webview = [SlintToolbarTest]::Webview($window)
    Wait-Check 'WebView sous la barre au DPI courant' { Check-Bounds }
    [SlintToolbarTest]::Target = $window
    if (!$SkipKeyboard) {
        [SlintToolbarTest]::Activate($window)
        Wait-Check 'Fenêtre de test au premier plan' { [SlintToolbarTest]::GetForegroundWindow() -eq $window }
    }
    Save-Screenshot 'slint-toolbar-dark.png'
    Enter-Address "$BaseUrl/a"
    Wait-Page 'A'
    Enter-Address "$BaseUrl/b"
    Wait-Page 'B'
    Click 'Retour (Alt+←)'
    Wait-Page 'A'
    Click 'Avancer (Alt+→)'
    Wait-Page 'B'
    Check-Reload 'Bouton Actualiser recharge réellement' { Click 'Actualiser (F5)' }
    if (!$SkipKeyboard) {
        Enter-Address "$BaseUrl/a" -Keyboard
        Wait-Page 'A'
        Enter-Address "$BaseUrl/b" -Keyboard
        Wait-Page 'B'
        Wait-Check 'Focus dans WebView après Entrée' { [SlintToolbarTest]::Focus($window) -ne $window }
        [SlintToolbarTest]::Keys(@(18,37)); Wait-Page 'A'
        [SlintToolbarTest]::Keys(@(18,39)); Wait-Page 'B'
        Check-Reload 'F5 depuis WebView' { [SlintToolbarTest]::Keys(@(116)) }
        Check-Reload 'Ctrl+R depuis WebView' { [SlintToolbarTest]::Keys(@(17,82)) }
        [SlintToolbarTest]::Keys(@(17,76))
        Wait-Check 'Ctrl+L depuis WebView' { $address.Current.HasKeyboardFocus }
        [SlintToolbarTest]::Keys(@(9))
        Wait-Check 'Tab vers le moteur' { (Find-Control 'Moteur de recherche : Google (changer)').Current.HasKeyboardFocus }
        [SlintToolbarTest]::Keys(@(9))
        Wait-Check 'Tab vers Rechercher' { (Find-Control 'Rechercher').Current.HasKeyboardFocus }
        [SlintToolbarTest]::Keys(@(16,9))
        Wait-Check 'Maj+Tab vers le moteur' { (Find-Control 'Moteur de recherche : Google (changer)').Current.HasKeyboardFocus }
        [SlintToolbarTest]::Keys(@(17,76))
        Wait-Check 'Adresse focalisée avant Échap' { $address.Current.HasKeyboardFocus }
        [SlintToolbarTest]::Keys(@(27))
        Wait-Check 'Échap rend le focus à WebView' { [SlintToolbarTest]::Focus($window) -ne $window }
        Enter-Address 'javascript:météo à Paris' -Keyboard
        Wait-Check 'Accents saisis au clavier, navigation interdite' { (Address-Value) -eq 'javascript:météo à Paris' -and $null -ne (Find-Control 'Seules les adresses HTTP et HTTPS sont acceptées.') }
    }
    Enter-Address 'javascript:alert(1)'
    Wait-Check 'Adresse interdite refusée, saisie conservée' { (Address-Value) -eq 'javascript:alert(1)' -and $null -ne (Find-Control 'Seules les adresses HTTP et HTTPS sont acceptées.') }
    Click 'Accueil (Alt+Début)'
    Wait-Check 'Bouton Accueil et adresse vide' { $process.MainWindowTitle -like 'Accueil*' -and (Address-Value) -eq '' }
    foreach ($engine in @('Google','Bing')) {
        Wait-Check "Moteur $engine visible" { $null -ne (Find-Control "Moteur de recherche : $engine (changer)") }
        Click "Moteur de recherche : $engine (changer)"
    }
    Wait-Check 'Cycle revient à Google' { $null -ne (Find-Control 'Moteur de recherche : Google (changer)') }
    if ($OnlineSearch) {
        foreach ($item in @(@('Google','www.google.com'), @('Bing','www.bing.com'))) {
            Enter-Address 'météo à Paris'
            $domain = $item[1]
            Wait-Check "Recherche réelle sur $domain" { (Address-Value) -like "https://$domain/*" } -Timeout 60
            Click 'Accueil (Alt+Début)'
            Wait-Check 'Accueil après recherche' { $process.MainWindowTitle -like 'Accueil*' -and (Address-Value) -eq '' }
            Click "Moteur de recherche : $($item[0]) (changer)"
        }
    }
    Click 'Settings'
    Click 'Apparence'
    if (!$SkipKeyboard) {
        Click-Mouse 'Moteur de recherche : Google (changer)'
        Wait-Check 'Clic souris sur le moteur : Bing' { $null -ne (Find-Control 'Moteur de recherche : Bing (changer)') }
        Click 'Moteur de recherche : Bing (changer)'
        Wait-Check 'Moteur Google' { $null -ne (Find-Control 'Moteur de recherche : Google (changer)') }
        Click 'Moteur de recherche : Google (changer)'
        Click-Mouse 'Activer le thème clair'
    } else { Click 'Activer le thème clair' }
    Wait-Check 'Thème clair' { $null -ne (Find-Control 'Activer le thème sombre') }
    Save-Screenshot 'slint-toolbar-light.png'
    Click 'Activer le thème sombre'
    Wait-Check 'Thème sombre' { $null -ne (Find-Control 'Activer le thème clair') }
    if ($ApplicationTabs) {
        Click 'Historique'
        Wait-Check 'Historique visible et WebView masquee' { $null -ne (Find-Control "Filtrer l'historique") -and ![SlintToolbarTest]::IsWindowVisible($webview) }
        Wait-Check 'Pages A et B enregistrees' { $null -ne (Find-Control "Ouvrir $BaseUrl/a") -and $null -ne (Find-Control "Ouvrir $BaseUrl/b") }
        Set-Value "Filtrer l'historique" '/b'
        Wait-Check 'Filtre historique par adresse' { $null -ne (Find-Control "Ouvrir $BaseUrl/b") -and $null -eq (Find-Control "Ouvrir $BaseUrl/a") }
        Click "Ouvrir $BaseUrl/b"
        Wait-Page 'B'
        Wait-Check 'Reouverture historique restaure la WebView' { [SlintToolbarTest]::IsWindowVisible($webview) }
        Click 'Settings'
        Wait-Check 'Sous onglets Settings accessibles' { $null -ne (Find-Control 'Intégration IA') }
        Click 'Intégration IA'
        Wait-Check 'Champs Settings accessibles' { $null -ne (Find-Control 'Endpoint IA') -and $null -ne (Find-Control 'Modèle IA') -and $null -ne (Find-Control 'Clé API IA') }
        Set-Value 'Endpoint IA' "$BaseUrl/v1"
        Set-Value 'Modèle IA' 'mock-model'
        Set-Value 'Clé API IA' 'mock-session-key'
        Click 'Enregistrer les paramètres'
        $settingsFile = Join-Path $info.EnvironmentVariables['MINI_NAVIGATOR_DATA_DIR'] 'ai-settings.json'
        Wait-Check 'Endpoint et modele sauvegardes sans cle' {
            if (!(Test-Path $settingsFile)) { return $false }
            $saved = Get-Content $settingsFile -Raw | ConvertFrom-Json
            $saved.endpoint -eq "$BaseUrl/v1" -and $saved.model -eq 'mock-model' -and (Get-Content $settingsFile -Raw) -notmatch 'mock-session-key|"key"'
        }
        $beforeAi = [int](Invoke-WebRequest "$BaseUrl/count/v1/chat/completions" -UseBasicParsing).Content
        Click 'IA'
        Wait-Check 'Champ message IA accessible' { $null -ne (Find-Control "Message pour l'IA") }
        Wait-Check 'Aucun appel IA automatique' { [int](Invoke-WebRequest "$BaseUrl/count/v1/chat/completions" -UseBasicParsing).Content -eq $beforeAi }
        Set-Value "Message pour l'IA" 'Bonjour'
        Wait-Check 'Envoi IA disponible apres saisie' { $control = Find-Control 'Envoyer'; $null -ne $control -and $control.Current.IsEnabled }
        Click 'Envoyer'
        Wait-Check 'Conversation IA avec serveur local' { (Get-Value 'Conversation IA') -like '*Reponse IA de test*' }
        Click 'Résumer la page'
        Wait-Check 'Resume de page a la demande' { [int](Invoke-WebRequest "$BaseUrl/count/v1/chat/completions" -UseBasicParsing).Content -eq $beforeAi + 2 }
        Wait-Check 'Resume termine sans blocage' { (Find-Control 'Nouvelle conversation').Current.IsEnabled }
        Click 'Nouvelle conversation'
        Wait-Check 'Conversation effacee' { (Get-Value 'Conversation IA') -eq '' }
        Click 'Historique'
        Wait-Check 'Retour au filtre historique' { $null -ne (Find-Control "Filtrer l'historique") }
        Set-Value "Filtrer l'historique" ''
        Click "Effacer l'historique"
        Wait-Check 'Confirmation avant suppression historique' { $null -ne (Find-Control 'Confirmer la suppression') }
        Click 'Confirmer la suppression'
        $historyFile = Join-Path $info.EnvironmentVariables['MINI_NAVIGATOR_DATA_DIR'] 'history.json'
        Wait-Check 'Suppression historique persistee' { (Get-Content $historyFile -Raw | ConvertFrom-Json).entries.Count -eq 0 }
        Click 'Navigateur'
        Wait-Check 'Page conservee apres changement onglets' { [SlintToolbarTest]::IsWindowVisible($webview) -and (Address-Value) -eq "$BaseUrl/b" }
    }
    $rect = New-Object SlintToolbarTest+RECT
    $null = [SlintToolbarTest]::GetWindowRect($window,[ref]$rect)
    $null = [SlintToolbarTest]::MoveWindow($window,$rect.Left,$rect.Top,700,500,$true)
    Wait-Check 'Redimensionnement : WebView et barre séparées' { Check-Bounds }
    if (!$SkipKeyboard) {
        [SlintToolbarTest]::Activate($window)
        Wait-Check 'Fenêtre réactivée' { [SlintToolbarTest]::GetForegroundWindow() -eq $window }
        Enter-Address "$BaseUrl/b" -Keyboard; Wait-Page 'B'
        [SlintToolbarTest]::Keys(@(18,36))
        Wait-Check 'Alt+Début depuis WebView' { $process.MainWindowTitle -like 'Accueil*' -and (Address-Value) -eq '' }
    }
    $report = [PSCustomObject]@{ TestedAt=(Get-Date).ToString('o'); Executable=$info.FileName; Keyboard=(!$SkipKeyboard); OnlineSearch=[bool]$OnlineSearch; Dpi=[SlintToolbarTest]::GetDpiForWindow($window); WebViews=[SlintToolbarTest]::WebviewCount($window); Checks=$checks.ToArray() }
    $reportName = if ($ApplicationTabs) { 'slint-application-tabs-test-results.json' } else { 'slint-toolbar-test-results.json' }
    $report | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $PSScriptRoot $reportName) -Encoding UTF8
} finally {
    if (!$process.HasExited) {
        $null = $process.CloseMainWindow()
        if (!$process.WaitForExit(10000)) { Stop-Process -Id $process.Id -ErrorAction SilentlyContinue }
    }
    if ($process.HasExited) { $stderr.GetAwaiter().GetResult() | Set-Content (Join-Path $PSScriptRoot 'slint-toolbar-test-stderr.txt') -Encoding UTF8 }
}
