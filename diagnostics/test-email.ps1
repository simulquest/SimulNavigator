param([string]$ExecutablePath = '')

# Smoke test sans OAuth, connexion réseau Gmail ni vrai compte. Profil isolé.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Security
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class EmailSmoke {
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr wparam, IntPtr lparam);
}
'@
if (!$ExecutablePath) { $ExecutablePath = Join-Path $PSScriptRoot '..\target\debug\SimulNavigator.exe' }
$ExecutablePath = (Resolve-Path $ExecutablePath).Path
$profile = Join-Path 'C:\Windows\Temp\opencode' ('email-smoke-' + [guid]::NewGuid())
$null = New-Item -ItemType Directory -Path $profile
$vault = Join-Path $profile 'email-accounts.json'
$checks = [System.Collections.Generic.List[string]]::new()
$script:process = $null
function Find-Control([string]$Name) {
    $condition = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty, $Name)
    $script:root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $condition)
}
function Find-Match([string]$Pattern) {
    foreach ($control in $script:root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)) { if ($control.Current.Name -like $Pattern) { return $control } }
}
function Check([string]$CheckName, [scriptblock]$Test) {
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    do {
        $script:process.Refresh()
        if ($script:process.HasExited) { throw "Application arrêtée : $($script:stderr.GetAwaiter().GetResult())" }
        if (& $Test) { $checks.Add($CheckName); Write-Host "OK : $CheckName"; return }
        Start-Sleep -Milliseconds 100
    } while ([DateTime]::UtcNow -lt $deadline)
    if ($script:root) {
        $script:root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition) | ForEach-Object {
            [PSCustomObject]@{ name = $_.Current.Name; type = $_.Current.ControlType.ProgrammaticName; enabled = $_.Current.IsEnabled }
        } | ConvertTo-Json -Depth 3 | Set-Content (Join-Path $profile 'ui-failure.json') -Encoding UTF8
    }
    throw "Échec : $CheckName ; fenêtre : $($script:process.MainWindowTitle) ; profil : $profile"
}
function Click([string]$Name) {
    Check "Bouton disponible : $Name" { $control = Find-Control $Name; $control -and $control.Current.IsEnabled }
    (Find-Control $Name).GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}
function Start-Browser {
    $info = [System.Diagnostics.ProcessStartInfo]::new()
    $info.FileName = $ExecutablePath; $info.UseShellExecute = $false; $info.CreateNoWindow = $true
    $info.EnvironmentVariables['MINI_NAVIGATOR_DATA_DIR'] = $profile
    $info.EnvironmentVariables['WEBVIEW2_USER_DATA_FOLDER'] = $profile
    $info.RedirectStandardError = $true
    $script:process = [System.Diagnostics.Process]::Start($info)
    $script:stderr = $script:process.StandardError.ReadToEndAsync()
    $deadline = [DateTime]::UtcNow.AddSeconds(90)
    do {
        $script:process.Refresh()
        if ($script:process.HasExited) { throw "Application arrêtée : $($script:stderr.GetAwaiter().GetResult())" }
        if ($script:process.MainWindowHandle -ne 0 -and $script:process.MainWindowTitle -like 'Accueil*') { break }
        Start-Sleep -Milliseconds 150
    } while ([DateTime]::UtcNow -lt $deadline)
    if ($script:process.MainWindowHandle -eq 0 -or $script:process.MainWindowTitle -notlike 'Accueil*') { throw 'Fenêtre principale introuvable.' }
    $script:window = $script:process.MainWindowHandle
    $script:root = [System.Windows.Automation.AutomationElement]::FromHandle($script:window)
    Check 'Onglet Email accessible' { $null -ne (Find-Control 'Email') }
}
function Stop-Browser {
    if ($script:process -and !$script:process.HasExited) {
        $null = [EmailSmoke]::PostMessage($script:window, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
        if (!$script:process.WaitForExit(10000)) { Stop-Process -Id $script:process.Id }
    }
    if ($script:stderr -and $script:stderr.GetAwaiter().GetResult() -match 'fake-refresh|fake-access|fake-client-secret') { throw 'Jeton de test dans les journaux.' }
}
function Seed-Vault([int]$Count) {
    $config = @{ client_id = '123-test.apps.googleusercontent.com'; client_secret = 'fake-client-secret' }
    $accounts = @()
    for ($i = 0; $i -lt $Count; $i++) { $accounts += @{ email = "test$i@example.com"; client = $config; access_token = "fake-access-$i"; refresh_token = "fake-refresh-$i"; expires_at = 9999999999 } }
    $document = @{ config = $config; accounts = $accounts } | ConvertTo-Json -Depth 8 -Compress
    $protected = [System.Security.Cryptography.ProtectedData]::Protect([Text.Encoding]::UTF8.GetBytes($document), [Text.Encoding]::UTF8.GetBytes('MiniNavigator/email/v1'), [System.Security.Cryptography.DataProtectionScope]::CurrentUser)
    # JSON sans BOM, compatible avec le lecteur Rust.
    [IO.File]::WriteAllText($vault, (@{ version = 1; protected = [Convert]::ToBase64String($protected) } | ConvertTo-Json), [Text.UTF8Encoding]::new($false))
}
try {
    Start-Browser; Click 'Email'
    Check 'Panneau Email affiché' { $null -ne (Find-Control 'Email · Gmail') }
    Check 'Configuration disponible sans compte' { (Find-Control 'Configurer Google…').Current.IsEnabled }
    Check 'Connexion désactivée avant configuration OAuth' { $control = Find-Control 'Connecter Google'; $control -and !$control.Current.IsEnabled }
    Check 'Aucun coffre créé implicitement' { !(Test-Path $vault) }
    Click 'Settings'; Check 'Navigation Settings préservée' { $null -ne (Find-Control 'Mots de passe') }
    Click 'Téléchargements'; Check 'Navigation téléchargements préservée' { $null -ne (Find-Control 'Enregistrer le dossier') }
    Click 'Email'; Check 'Retour au panneau Email' { $null -ne (Find-Control 'Email · Gmail') }
    Stop-Browser
    Seed-Vault 2; $before = [IO.File]::ReadAllText($vault)
    Start-Browser; Click 'Email'
    Check 'Configuration OAuth relue après redémarrage' { (Find-Control 'Connecter Google').Current.IsEnabled }
    Check 'Sélecteur multi-comptes accessible' { $null -ne (Find-Control 'Comptes Google Email') -and $null -ne (Find-Control 'Ouvrir ce compte') }
    Check 'Pas de chargement Gmail implicite au démarrage' { $null -ne (Find-Match 'Sélectionnez un compte*') }
    Check 'Aucune autorisation en clair dans le coffre' { [IO.File]::ReadAllText($vault) -notmatch 'test0@example.com|test1@example.com|fake-access|fake-refresh|fake-client-secret' }
    Stop-Browser
    if ([IO.File]::ReadAllText($vault) -ne $before) { throw 'Coffre modifié sans action.' }
    Seed-Vault 20
    Start-Browser; Click 'Email'
    Check 'Sélecteur compatible avec 20 comptes' { $null -ne (Find-Control 'Comptes Google Email') -and (Find-Control 'Ouvrir ce compte').Current.IsEnabled }
    Stop-Browser
    [IO.File]::WriteAllText($vault, 'coffre-corrompu')
    Start-Browser; Click 'Email'
    Check 'Coffre corrompu signalé' { $null -ne (Find-Match 'Coffre Email illisible*') }
    Check 'Import désactivé sur coffre corrompu' { $control = Find-Control 'Configurer Google…'; $control -and !$control.Current.IsEnabled }
    Check 'Connexion désactivée sur coffre corrompu' { $control = Find-Control 'Connecter Google'; $control -and !$control.Current.IsEnabled }
    Check 'Coffre corrompu préservé' { [IO.File]::ReadAllText($vault) -eq 'coffre-corrompu' }
    @{ passed = $checks.Count; checks = $checks; executable = $ExecutablePath; profile = $profile; completed = [DateTime]::UtcNow.ToString('o'); real_google_account_tested = $false } | ConvertTo-Json -Depth 5 | Set-Content (Join-Path $PSScriptRoot 'email-test-results.json') -Encoding UTF8
    Write-Host "$($checks.Count) vérifications réussies. Aucun vrai compte Google utilisé."
} finally { Stop-Browser }
