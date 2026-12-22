param([string]$ExecutablePath = '')

# Profil isolé et serveur loopback. Aucune frappe globale, aucun vrai mot de passe.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @'
using System;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Threading;
using System.Runtime.InteropServices;
public static class CredentialsTest {
    static TcpListener first, second;
    static volatile bool stopped;
    public static int Submissions;
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint message, IntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr data);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint process);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd, StringBuilder text, int max);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern bool ScreenToClient(IntPtr hwnd,ref POINT point);
    struct POINT { public int X,Y; }
    public static void ClickAt(IntPtr hwnd,int x,int y) {
        var point=new POINT { X=x,Y=y }; ScreenToClient(hwnd,ref point);
        var position=(IntPtr)((point.Y<<16)|(point.X&0xffff));
        PostMessage(hwnd,0x200,IntPtr.Zero,position);
        PostMessage(hwnd,0x201,(IntPtr)1,position);
        PostMessage(hwnd,0x202,IntPtr.Zero,position);
    }
    public delegate bool EnumProc(IntPtr hwnd, IntPtr data);
    public static string Title(IntPtr hwnd) {
        var text=new StringBuilder(1024); GetWindowText(hwnd,text,text.Capacity); return text.ToString();
    }
    public static IntPtr Dialog(int pid) {
        IntPtr result=IntPtr.Zero;
        EnumWindows(delegate(IntPtr hwnd, IntPtr data) {
            uint process; GetWindowThreadProcessId(hwnd,out process);
            var text=new StringBuilder(256); GetWindowText(hwnd,text,text.Capacity);
            if (process==pid && text.ToString()=="Identifiants — Mini Navigator" && IsWindowVisible(hwnd)) result=hwnd;
            return true;
        },IntPtr.Zero);
        return result;
    }
    public static int StartServer() {
        stopped=false;
        first=new TcpListener(IPAddress.Loopback,0); first.Start();
        second=new TcpListener(IPAddress.Loopback,0); second.Start();
        Listen(first); Listen(second);
        return ((IPEndPoint)first.LocalEndpoint).Port;
    }
    public static int SecondPort { get { return ((IPEndPoint)second.LocalEndpoint).Port; } }
    static void Listen(TcpListener server) {
        var thread=new Thread(delegate() {
            while (!stopped) {
                try { var client=server.AcceptTcpClient(); ThreadPool.QueueUserWorkItem(delegate(object state) { Serve((TcpClient)state); },client); }
                catch(SocketException) { if (!stopped) throw; }
                catch(ObjectDisposedException) { if (!stopped) throw; }
            }
        }); thread.IsBackground=true; thread.Start();
    }
    static void Serve(TcpClient client) {
        try {
            using(client) using(var stream=client.GetStream()) {
                client.ReceiveTimeout=5000;
                var reader=new StreamReader(stream,Encoding.ASCII,false,1024,true);
                var line=reader.ReadLine(); if(line==null) return;
                var route=line.Split(' ')[1];
                while(!String.IsNullOrEmpty(reader.ReadLine())) { }
                if(route.StartsWith("/submitted")) Interlocked.Increment(ref Submissions);
                var other="http://127.0.0.1:"+SecondPort+"/submitted";
                var form="<form method='"+(route=="/get" ? "get" : "post")+"' action='"+(route=="/cross-action" ? other : "/submitted")+"'>";
                form+="<label>Compte<input id=user autocomplete=username value='"+(route=="/prefilled" ? "compte-test" : "")+"'></label>";
                form+="<label>Secret<input id=pass type=password autocomplete='"+(route=="/new-password" ? "new-password" : "current-password")+"' value='"+(route=="/prefilled" ? "secret-test-é-42" : "")+"'></label>";
                if(route=="/ambiguous") form+="<input type=password>";
                form+="<button type=submit "+(route=="/cross-button" ? "formaction='"+other+"'" : "")+">Connexion</button></form>";
                if(route=="/frame") form="<iframe src='/prefilled'></iframe>";
                var js="<script>const mark=()=>{document.title='Login "+route+" user:'+(document.getElementById('user').value==='compte-test')+' pass:'+(document.getElementById('pass').value==='secret-test-é-42'?'original':document.getElementById('pass').value==='secret-modifié-99'?'updated':'none');};for(const e of document.querySelectorAll('input')) e.addEventListener('input',mark);</script>";
                var body=Encoding.UTF8.GetBytes("<!doctype html><meta charset=utf-8><title>Login "+route+"</title><h1>Test du coffre</h1>"+form+js);
                var header=Encoding.ASCII.GetBytes("HTTP/1.1 200 OK\r\nConnection: close\r\nCache-Control: no-store\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: "+body.Length+"\r\n\r\n");
                stream.Write(header,0,header.Length); stream.Write(body,0,body.Length);
            }
        } catch(IOException) { } catch(SocketException) { }
    }
    public static void StopServer() { stopped=true; if(first!=null) first.Stop(); if(second!=null) second.Stop(); }
}
'@

if (!$ExecutablePath) { $ExecutablePath = Join-Path $PSScriptRoot '..\target\debug\SimulNavigator.exe' }
$ExecutablePath = (Resolve-Path $ExecutablePath).Path
$profile = Join-Path 'C:\Windows\Temp\opencode' ('credentials-test-' + [guid]::NewGuid())
$null = New-Item -ItemType Directory -Path $profile
'{"hide_on_sites":false,"hide_on_videos":false}' | Set-Content (Join-Path $profile 'preferences.json') -Encoding ASCII
$baseUrl = 'http://127.0.0.1:' + [CredentialsTest]::StartServer()
$otherUrl = 'http://127.0.0.1:' + [CredentialsTest]::SecondPort
$vault = Join-Path $profile 'credentials.json'
$checks = [System.Collections.Generic.List[string]]::new()

function Find-Control([string]$Name) {
    if ($script:root.Current.NativeWindowHandle) {
        $script:root=[System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]$script:root.Current.NativeWindowHandle)
    }
    $condition = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty, $Name)
    $script:root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $condition)
}
function Find-Match([string]$Pattern) {
    foreach ($control in $script:root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)) {
        if ($control.Current.Name -like $Pattern) { return $control }
    }
}
function Click([string]$Name) {
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    do {
        $control = Find-Control $Name
        if ($control -and $control.Current.IsEnabled) { break }
        Start-Sleep -Milliseconds 100
    } while ([DateTime]::UtcNow -lt $deadline)
    if (!$control -or !$control.Current.IsEnabled) { throw "Contrôle absent ou désactivé : $Name" }
    $control.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}
function Set-Value([string]$Name, [string]$Value) {
    (Find-Control $Name).GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($Value)
}
function Get-Value([string]$Name) {
    (Find-Control $Name).GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value
}
function Wait-Check([string]$Name, [scriptblock]$Check, [int]$Timeout = 25) {
    $deadline = [DateTime]::UtcNow.AddSeconds($Timeout)
    do {
        $script:process.Refresh()
        if ($script:window) { $null=[CredentialsTest]::PostMessage($script:window,0x200,[IntPtr]::Zero,[IntPtr]::Zero) }
        if ($script:process.HasExited) { throw "Navigateur arrêté : $($script:stderr.Result)" }
        if (& $Check) { $checks.Add($Name); Write-Host "OK : $Name"; return }
        Start-Sleep -Milliseconds 120
    } while ([DateTime]::UtcNow -lt $deadline)
    # Ne pas exporter les valeurs d'accessibilité des champs de test.
    $title = [CredentialsTest]::Title($script:window)
    $status = Find-Match '*rempl*'
    throw "Échec : $Name (titre : $title ; statut : $($status.Current.Name) ; profil isolé : $profile)"
}
function Main-Root {
    $script:root = [System.Windows.Automation.AutomationElement]::FromHandle($script:window)
}
function Open-Credentials {
    Main-Root
    Wait-Check 'Clé accessible sur la page chargée' { $button = Find-Control 'Identifiants de ce site'; $button -and $button.Current.IsEnabled }
    Click 'Identifiants de ce site'
    Wait-Check 'Fenêtre des identifiants ouverte' { [CredentialsTest]::Dialog($script:process.Id) -ne [IntPtr]::Zero }
    $script:dialog = [CredentialsTest]::Dialog($script:process.Id)
    $script:root = [System.Windows.Automation.AutomationElement]::FromHandle($script:dialog)
}
function Close-Credentials {
    $null = [CredentialsTest]::PostMessage($script:dialog,0x10,[IntPtr]::Zero,[IntPtr]::Zero)
    Main-Root
    Wait-Check 'Fenêtre des identifiants fermée' { ![CredentialsTest]::IsWindowVisible($script:dialog) }
}
function Navigate([string]$Route, [string]$Origin = $baseUrl) {
    Main-Root; Click 'Navigateur'
    $address = Find-Control 'Recherche ou adresse web'
    $address.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue("$Origin$Route")
    $address.SetFocus()
    $null = [CredentialsTest]::PostMessage($script:window,0x100,[IntPtr]13,[IntPtr]0x001C0001)
    $null = [CredentialsTest]::PostMessage($script:window,0x101,[IntPtr]13,[IntPtr]0xC01C0001)
    # L'initialisation différée fait désormais partie de la première navigation.
    Wait-Check "Page $Route chargée" { [CredentialsTest]::Title($script:window) -eq "Login $Route — Mini Navigator" } -Timeout 90
}
function Open-Settings {
    Main-Root; Click 'Settings'
    Wait-Check 'Sections Settings accessibles' { $null -ne (Find-Control 'Mots de passe') }
    $bounds=(Find-Control 'Mots de passe').Current.BoundingRectangle
    # Clic natif ciblé : renouveler l'arbre UIA lors de la création conditionnelle du panneau.
    [CredentialsTest]::ClickAt($script:window,[int]($bounds.Left+$bounds.Width/2),[int]($bounds.Top+$bounds.Height/2))
    Wait-Check 'Gestionnaire dans Settings' { $null -ne (Find-Control "Site de l'identifiant") }
}
function Start-Browser {
    $info = New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName = $ExecutablePath; $info.UseShellExecute = $false; $info.CreateNoWindow = $true
    $info.EnvironmentVariables['MINI_NAVIGATOR_DATA_DIR'] = $profile
    $info.EnvironmentVariables['WEBVIEW2_USER_DATA_FOLDER'] = $profile
    $info.RedirectStandardError = $true
    $script:process = [System.Diagnostics.Process]::Start($info)
    $script:stderr = $script:process.StandardError.ReadToEndAsync()
    Wait-Check 'Fenêtre initialisée' { $script:process.MainWindowHandle -ne 0 -and $script:process.MainWindowTitle -like 'Accueil*' } -Timeout 90
    $script:window = $script:process.MainWindowHandle; Main-Root
}
function Stop-Browser {
    if ($script:process -and !$script:process.HasExited) {
        $null = [CredentialsTest]::PostMessage($script:window,0x10,[IntPtr]::Zero,[IntPtr]::Zero)
        if (!$script:process.WaitForExit(10000)) { Stop-Process -Id $script:process.Id }
    }
    if ($script:stderr) {
        $log = $script:stderr.GetAwaiter().GetResult()
        if ($log -match 'secret-test|secret-modifié') { throw 'Un secret est apparu dans les journaux.' }
    }
}

try {
    Start-Browser
    Wait-Check "Clé désactivée sur l'accueil" { !(Find-Control 'Identifiants de ce site').Current.IsEnabled }
    Navigate '/prefilled'
    Open-Credentials
    Wait-Check 'Aucune sauvegarde implicite' { !(Test-Path $vault) }
    Click 'Lire les identifiants de la page'
    Wait-Check 'Lecture explicite du formulaire' { (Get-Value 'Identifiant à sauvegarder') -eq 'compte-test' -and $null -ne (Find-Match 'Identifiants lus*') }
    Wait-Check "Mot de passe masqué dans l'accessibilité" { (Get-Value 'Mot de passe à sauvegarder') -eq '' }
    Click 'Enregistrer les identifiants'
    Wait-Check 'Confirmation obligatoire sans écriture préalable' { $null -ne (Find-Control "Confirmer l'enregistrement") -and !(Test-Path $vault) }
    Click 'Annuler'
    Wait-Check 'Annulation efface les champs sans enregistrer' { (Get-Value 'Identifiant à sauvegarder') -eq '' -and !(Test-Path $vault) }
    Click 'Lire les identifiants de la page'
    Wait-Check 'Nouvelle lecture du formulaire' { (Get-Value 'Identifiant à sauvegarder') -eq 'compte-test' }
    Click 'Enregistrer les identifiants'; Click "Confirmer l'enregistrement"
    Wait-Check 'Coffre écrit uniquement après confirmation' { (Test-Path $vault) -and $null -ne (Find-Control 'Remplir avec compte-test') }
    $document = Get-Content $vault -Raw -Encoding UTF8
    Wait-Check 'Identifiant, site et mot de passe absents du JSON en clair' { $document -notmatch 'compte-test|secret-test|127.0.0.1' -and ($document | ConvertFrom-Json).entries.Count -eq 1 }
    Close-Credentials
    Navigate '/login'
    Wait-Check 'Aucun remplissage automatique' { [CredentialsTest]::Title($script:window) -eq 'Login /login — Mini Navigator' }
    Open-Credentials; Click 'Remplir avec compte-test'
    Wait-Check 'Remplissage du compte sur le site exact' { [CredentialsTest]::Title($script:window) -eq 'Login /login user:true pass:original — Mini Navigator' }
    Wait-Check 'Aucune soumission automatique du formulaire' { [CredentialsTest]::Submissions -eq 0 }
    Close-Credentials
    foreach ($route in @('/get','/cross-action','/cross-button','/new-password','/ambiguous','/frame')) {
        Navigate $route; Open-Credentials; Click 'Remplir avec compte-test'
        Wait-Check "Remplissage refusé : $route" { $null -ne (Find-Match 'Remplissage refusé*') -and [CredentialsTest]::Title($script:window) -eq "Login $route — Mini Navigator" }
        Close-Credentials
    }
    Navigate '/login' $otherUrl; Open-Credentials
    Wait-Check 'Isolation des origines, y compris le port' { $null -eq (Find-Control 'Remplir avec compte-test') }
    Close-Credentials
    Open-Settings
    Set-Value 'Filtrer les identifiants' 'absent'
    Wait-Check 'Filtre du coffre' { $null -eq (Find-Control "Modifier compte-test sur $baseUrl") }
    Set-Value 'Filtrer les identifiants' ''
    Wait-Check 'Compte visible après suppression du filtre' { $null -ne (Find-Control "Modifier compte-test sur $baseUrl") }
    Click "Modifier compte-test sur $baseUrl"
    Wait-Check 'Modification sans révéler le mot de passe existant' { (Get-Value "Site de l'identifiant") -eq $baseUrl -and (Get-Value 'Mot de passe du coffre') -eq '' }
    Set-Value 'Mot de passe du coffre' 'secret-modifié-99'
    Click "Sauvegarder l'identifiant"; Click 'Confirmer la sauvegarde'
    Wait-Check 'Mise à jour sans doublon' { (Get-Content $vault -Raw -Encoding UTF8 | ConvertFrom-Json).entries.Count -eq 1 -and (Get-Content $vault -Raw -Encoding UTF8) -ne $document }
    Wait-Check 'Éditeur réinitialisé après sauvegarde' { (Get-Value "Site de l'identifiant") -eq '' -and (Get-Value 'Identifiant du coffre') -eq '' -and !(Find-Control "Site de l'identifiant").GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.IsReadOnly }
    Set-Value "Site de l'identifiant" 'http://example.com'
    Set-Value 'Identifiant du coffre' 'refusé'
    Set-Value 'Mot de passe du coffre' 'test-sans-secret'
    Click "Sauvegarder l'identifiant"; Click 'Confirmer la sauvegarde'
    Wait-Check 'HTTP distant refusé sans modifier le coffre' { $null -ne (Find-Match 'HTTPS requis*') -and (Get-Content $vault -Raw -Encoding UTF8 | ConvertFrom-Json).entries.Count -eq 1 }
    Click 'Nouvel identifiant'
    Set-Value "Site de l'identifiant" $otherUrl
    Set-Value 'Identifiant du coffre' 'autre-compte'
    Set-Value 'Mot de passe du coffre' 'autre-secret'
    Click "Sauvegarder l'identifiant"; Click 'Confirmer la sauvegarde'
    Wait-Check "Ajout manuel d'un second compte" { (Get-Content $vault -Raw -Encoding UTF8 | ConvertFrom-Json).entries.Count -eq 2 }
    Stop-Browser; Start-Browser
    Navigate '/login'; Open-Credentials; Click 'Remplir avec compte-test'
    Wait-Check 'Coffre déchiffré après redémarrage et nouveau mot de passe utilisé' { [CredentialsTest]::Title($script:window) -eq 'Login /login user:true pass:updated — Mini Navigator' }
    Close-Credentials; Open-Settings
    Click "Supprimer compte-test sur $baseUrl"
    Click 'Annuler la suppression'
    Wait-Check 'Suppression annulée préserve le compte' { (Get-Content $vault -Raw -Encoding UTF8 | ConvertFrom-Json).entries.Count -eq 2 -and $null -eq (Find-Control "Confirmer la suppression de l'identifiant") }
    Click "Supprimer compte-test sur $baseUrl"; Click "Confirmer la suppression de l'identifiant"
    Wait-Check 'Suppression confirmée et persistée' { (Get-Content $vault -Raw -Encoding UTF8 | ConvertFrom-Json).entries.Count -eq 1 -and $null -eq (Find-Control "Modifier compte-test sur $baseUrl") }
    Stop-Browser
    [IO.File]::WriteAllText($vault,'{"version":1,"entries":[{"id":1,"protected":"invalide"}]}',[Text.UTF8Encoding]::new($false))
    $corrupt = Get-Content $vault -Raw -Encoding UTF8
    Start-Browser; Open-Settings
    Wait-Check 'Coffre corrompu désactivé et fichier préservé' { !(Find-Control "Site de l'identifiant").Current.IsEnabled -and (Get-Content $vault -Raw -Encoding UTF8) -eq $corrupt -and $null -ne (Find-Match 'Coffre illisible*') }
    Wait-Check 'Aucune connexion soumise durant les tests' { [CredentialsTest]::Submissions -eq 0 }
    [PSCustomObject]@{ TestedAt=(Get-Date).ToString('o'); Executable=$ExecutablePath; Profile=$profile; Checks=$checks.ToArray() } |
        ConvertTo-Json -Depth 4 | Set-Content (Join-Path $PSScriptRoot 'credentials-test-results.json') -Encoding UTF8
} finally {
    Stop-Browser
    [CredentialsTest]::StopServer()
}
