param([string]$ExecutablePath = '')

# Données de démonstration dans un profil temporaire, sans clavier global ni site chargé.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing, System.Windows.Forms
Add-Type -ReferencedAssemblies 'System.Drawing' @'
using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
public static class RestyleTest {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left,Top,Right,Bottom; }
    [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr hwnd,int x,int y,int w,int h,bool repaint);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd,out RECT rect);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr hwnd,out RECT rect);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd,uint msg,IntPtr wparam,IntPtr lparam);
    public static void ScrollDown(IntPtr hwnd) {
        RECT rect; GetClientRect(hwnd,out rect);
        int point=((rect.Bottom*2/3)<<16)|(rect.Right/2);
        PostMessage(hwnd,0x200,IntPtr.Zero,(IntPtr)point);
        PostMessage(hwnd,0x20A,(IntPtr)(-360<<16),IntPtr.Zero);
    }
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd,IntPtr dc,uint flags);
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr context);
    public static void Capture(IntPtr hwnd,string path) {
        RECT rect; GetWindowRect(hwnd,out rect);
        using(var bitmap=new Bitmap(rect.Right-rect.Left,rect.Bottom-rect.Top))
        using(var graphics=Graphics.FromImage(bitmap)) {
            IntPtr dc=graphics.GetHdc();
            try { if(!PrintWindow(hwnd,dc,2)) throw new Exception("PrintWindow a échoué"); }
            finally { graphics.ReleaseHdc(dc); }
            bitmap.Save(path,ImageFormat.Png);
        }
    }
}
'@
$null = [RestyleTest]::SetProcessDpiAwarenessContext([IntPtr](-4))
if (!$ExecutablePath) { $ExecutablePath = Join-Path $PSScriptRoot '..\target\debug\SimulNavigator.exe' }
$profile = Join-Path 'C:\Windows\Temp\opencode' ('restyle-test-' + [guid]::NewGuid())
$null = New-Item -ItemType Directory -Path $profile
$utf8 = [System.Text.UTF8Encoding]::new($false)
$sites = @(
    @{ name='Gmail'; url='https://mail.google.com/' },
    @{ name='Spotify'; url='https://open.spotify.com/' },
    @{ name='YouTube'; url='https://www.youtube.com/' },
    @{ name='Notion'; url='https://www.notion.so/' },
    @{ name='Figma'; url='https://www.figma.com/' },
    @{ name='Netflix'; url='https://www.netflix.com/' }
)
$preferences = Join-Path $profile 'preferences.json'
[IO.File]::WriteAllText($preferences,(@{ shortcuts=$sites; hide_on_sites=$false } | ConvertTo-Json -Depth 5),$utf8)
$now = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
$entries = @(
    @{ title='GitHub'; url='https://github.com/'; visited_at=$now-3600 },
    @{ title='Documentation Slint'; url='https://docs.slint.dev/'; visited_at=$now-7200 },
    @{ title='Wikipedia'; url='https://fr.wikipedia.org/'; visited_at=$now-86400 },
    @{ title='Reddit'; url='https://reddit.com/'; visited_at=$now-172800 },
    @{ title='Site sans logo'; url='https://example.org/'; visited_at=$now-60 },
    @{ title='Google'; url='https://www.google.com/'; visited_at=$now-30 }
)
[IO.File]::WriteAllText((Join-Path $profile 'history.json'),(@{ entries=$entries } | ConvertTo-Json -Depth 5),$utf8)
$info = New-Object System.Diagnostics.ProcessStartInfo
$info.FileName = (Resolve-Path $ExecutablePath).Path
$info.UseShellExecute=$false; $info.CreateNoWindow=$true; $info.RedirectStandardError=$true
$info.EnvironmentVariables['MINI_NAVIGATOR_DATA_DIR']=$profile
$info.EnvironmentVariables['WEBVIEW2_USER_DATA_FOLDER']=$profile
$process = [System.Diagnostics.Process]::Start($info)
$stderr = $process.StandardError.ReadToEndAsync()
$checks = [System.Collections.Generic.List[string]]::new()
function Find-Control([string]$Name) {
    $script:root=[System.Windows.Automation.AutomationElement]::FromHandle($window)
    $condition=[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty,$Name)
    $currentRoot=[System.Windows.Automation.AutomationElement]::FromHandle($process.MainWindowHandle)
    $currentRoot.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$condition)
}
function Wait-Check([string]$CheckName,[scriptblock]$Check) {
    $deadline=[DateTime]::UtcNow.AddSeconds(45)
    do {
        $process.Refresh()
        if ($window) { $null=[RestyleTest]::PostMessage($window,0x200,[IntPtr]::Zero,[IntPtr]::Zero) }
        if ($process.HasExited) { throw "Navigateur fermé : $($stderr.Result)" }
        if (& $Check) { $checks.Add($CheckName); Write-Host "OK : $CheckName"; return }
        Start-Sleep -Milliseconds 150
    } while ([DateTime]::UtcNow -lt $deadline)
    if ($process.MainWindowHandle -ne 0) {
        $currentRoot=[System.Windows.Automation.AutomationElement]::FromHandle($process.MainWindowHandle)
        $currentRoot.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition) | ForEach-Object {
            [PSCustomObject]@{ Name=$_.Current.Name; Type=$_.Current.ControlType.ProgrammaticName; Bounds=$_.Current.BoundingRectangle.ToString(); Enabled=$_.Current.IsEnabled }
        } | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $profile 'failure-tree.json') -Encoding UTF8
        [RestyleTest]::Capture($process.MainWindowHandle,(Join-Path $profile 'failure.png'))
    }
    throw "Échec : $CheckName ; profil=$profile"
}
function Click([string]$Name) {
    Wait-Check "Contrôle disponible : $Name" { $control=Find-Control $Name; $null -ne $control -and $control.Current.IsEnabled }
    (Find-Control $Name).GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}
function Set-Value([string]$Name,[string]$Value) {
    (Find-Control $Name).GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($Value)
}
function Find-TestWindow([string]$Title) {
    $condition=[System.Windows.Automation.AndCondition]::new(
        [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::ProcessIdProperty,$process.Id),
        [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty,$Title))
    [System.Windows.Automation.AutomationElement]::RootElement.FindFirst([System.Windows.Automation.TreeScope]::Children,$condition)
}
try {
    Wait-Check 'Accueil initialisé' { $process.MainWindowHandle -ne 0 -and $process.MainWindowTitle -like 'Accueil*' }
    $window=$process.MainWindowHandle
    $root=[System.Windows.Automation.AutomationElement]::FromHandle($window)
    Wait-Check 'Activité réelle et raccourcis accessibles' { $null -ne (Find-Control 'Ouvrir https://github.com/') -and $null -ne (Find-Control 'Gmail') -and $null -ne (Find-Control 'Explorez plus loin.') }
    $scale=[RestyleTest]::GetDpiForWindow($window) / 96.0
    $area=[System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    foreach ($size in @(@(1200,760,'wide'),@(900,700,'medium'),@(640,600,'compact'))) {
        $w=[int][math]::Min($size[0]*$scale+16,$area.Width-40)
        $h=[int][math]::Min($size[1]*$scale+40,$area.Height-40)
        $null=[RestyleTest]::MoveWindow($window,$area.Left+20,$area.Top+20,$w,$h,$true)
        Wait-Check "Adresse et navigation accessibles ($($size[2]))" {
            $address=Find-Control 'Recherche ou adresse web'
            $bounds=$address.Current.BoundingRectangle
            $bounds.Width -ge 100 -and $bounds.Right -le $root.Current.BoundingRectangle.Right
        }
        Start-Sleep -Milliseconds 500
        [RestyleTest]::Capture($window,(Join-Path $PSScriptRoot "restyle-$($size[2]).png"))
    }
    $null=[RestyleTest]::MoveWindow($window,$area.Left+20,$area.Top+20,[int][math]::Min(1200*$scale+16,$area.Width-40),[int][math]::Min(760*$scale+40,$area.Height-40),$true)
    Click 'Onglets (1)'
    Wait-Check 'Masquer le panneau libère la largeur de l accueil' { $null -eq (Find-Control 'Adresse du nouvel onglet') }
    [RestyleTest]::Capture($window,(Join-Path $PSScriptRoot 'restyle-home.png'))
    Click 'Ajouter un raccourci'
    Wait-Check 'Formulaire d ajout accessible' { $null -ne (Find-Control 'Adresse du raccourci') }
    [RestyleTest]::Capture($window,(Join-Path $PSScriptRoot 'restyle-shortcut-dialog.png'))
    Set-Value 'Adresse du raccourci' 'file:///secret'
    Click 'Ajouter'
    Wait-Check 'URL dangereuse refusée' { $null -ne (Find-Control 'Utilisez une adresse HTTP ou HTTPS sans identifiants.') -and (Get-Content $preferences -Raw -Encoding UTF8 | ConvertFrom-Json).shortcuts.Count -eq 6 }
    Set-Value 'Nom du raccourci' 'Exemple local'
    Set-Value 'Adresse du raccourci' 'example.org'
    Click 'Ajouter'
    Wait-Check 'Ajout persistant sans navigation' { (Get-Content $preferences -Raw -Encoding UTF8 | ConvertFrom-Json).shortcuts.url -contains 'https://example.org/' -and $process.MainWindowTitle -like 'Accueil*' }
    Click 'Supprimer Exemple local'
    Wait-Check 'Suppression persistante du raccourci' { (Get-Content $preferences -Raw -Encoding UTF8 | ConvertFrom-Json).shortcuts.Count -eq 6 }
    Click 'Settings'
    Wait-Check 'Réglages conservés' { $null -ne (Find-Control 'Intégration IA') }
    Click 'Apparence'
    Wait-Check 'Option thème accessible après défilement des réglages' { if ($null -ne (Find-Control 'Activer le thème clair')) { return $true }; [RestyleTest]::ScrollDown($window); return $false }
    Click 'Activer le thème clair'
    Wait-Check 'Thème clair disponible' { $null -ne (Find-Control 'Activer le thème sombre') }
    Click 'Navigateur'
    Wait-Check 'Accueil conservé après changement de thème' { $null -ne (Find-Control 'Gmail') }
    Start-Sleep -Milliseconds 500
    [RestyleTest]::Capture($window,(Join-Path $PSScriptRoot 'restyle-light.png'))
    Click 'Settings'
    Click 'Apparence'
    Wait-Check 'Retour à l option thème' { if ($null -ne (Find-Control 'Activer le thème sombre')) { return $true }; [RestyleTest]::ScrollDown($window); return $false }
    Click 'Activer le thème sombre'
    Click 'Historique'
    Wait-Check 'Filtre et historique conservés' { $null -ne (Find-Control "Filtrer l'historique") -and $null -ne (Find-Control 'Ouvrir https://github.com/') }
    [RestyleTest]::Capture($window,(Join-Path $PSScriptRoot 'restyle-history.png'))
    Set-Value "Filtrer l'historique" 'aucun-resultat'
    Click 'Navigateur'
    Wait-Check 'Activité indépendante du filtre historique' { $null -ne (Find-Control 'Ouvrir https://github.com/') }
    Click 'Historique'
    Wait-Check 'Suppression non confirmée initialement' { $null -eq (Find-Control 'Confirmer la suppression') }
    Click "Effacer l'historique"
    Wait-Check 'Confirmation historique visible et accessible' {
        $confirmation=Find-Control 'Confirmer la suppression'
        $null -ne $confirmation -and $confirmation.Current.BoundingRectangle.Height -gt 0
    }
    [RestyleTest]::Capture($window,(Join-Path $PSScriptRoot 'restyle-history-confirmation.png'))
    Click 'Annuler'
    Wait-Check 'Annulation de suppression préserve l historique' {
        $null -eq (Find-Control 'Confirmer la suppression') -and (Get-Content (Join-Path $profile 'history.json') -Raw -Encoding UTF8 | ConvertFrom-Json).entries.Count -eq 6
    }
    Click "Effacer l'historique"
    Click 'Confirmer la suppression'
    Click 'Navigateur'
    Wait-Check 'Effacer l historique vide aussi l activité récente' { $null -eq (Find-Control 'Ouvrir https://github.com/') -and $null -ne (Find-Control 'Vos prochaines visites apparaîtront ici.') }
    [RestyleTest]::Capture($window,(Join-Path $PSScriptRoot 'restyle-empty.png'))
    Click 'Settings'
    Click "Mettre l'historique en pause"
    Click 'Navigateur'
    Wait-Check 'État vide explicite lorsque l historique est en pause' { $null -ne (Find-Control 'Historique en pause. Aucune nouvelle visite enregistrée.') }
    Click 'Téléchargements'
    Wait-Check 'État vide téléchargements explicite' { $null -ne (Find-Control 'Aucun téléchargement pour cette session.') }
    [RestyleTest]::Capture($window,(Join-Path $PSScriptRoot 'restyle-downloads-empty.png'))
    Click 'Email'
    Wait-Check 'État Email sans compte accessible' { $null -ne (Find-Control 'Email · Gmail') -and $null -ne (Find-Control 'Configurer Google…') }
    [RestyleTest]::Capture($window,(Join-Path $PSScriptRoot 'restyle-email.png'))
    Click 'Settings'
    Click 'Intégration IA'
    Wait-Check 'Configuration IA accessible' { $null -ne (Find-Control 'Endpoint IA') -and $null -ne (Find-Control 'Modèle IA') }
    [RestyleTest]::Capture($window,(Join-Path $PSScriptRoot 'restyle-ai-settings.png'))
    Click "Ouvrir l'assistant"
    Wait-Check 'Fenêtre assistant séparée conservée' { $null -ne (Find-TestWindow 'Assistant IA — Accueil') }
    $assistant=Find-TestWindow 'Assistant IA — Accueil'
    $messageCondition=[System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty,"Message pour l'IA")
    Wait-Check 'Saisie IA accessible sans envoi' { $null -ne $assistant.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$messageCondition) }
    [RestyleTest]::Capture([IntPtr]$assistant.Current.NativeWindowHandle,(Join-Path $PSScriptRoot 'restyle-assistant.png'))
    $assistant.GetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern).Close()
    @{ TestedAt=[DateTime]::UtcNow.ToString('o'); Executable=(Resolve-Path $ExecutablePath).Path; Dpi=[RestyleTest]::GetDpiForWindow($window); Profile=$profile; Checks=$checks.ToArray() } |
        ConvertTo-Json -Depth 4 | Set-Content (Join-Path $PSScriptRoot 'restyle-test-results.json') -Encoding UTF8
} finally {
    if (!$process.HasExited) {
        $null=$process.CloseMainWindow()
        if (!$process.WaitForExit(10000)) { Stop-Process -Id $process.Id }
    }
    $stderr.GetAwaiter().GetResult() | Set-Content (Join-Path $profile 'stderr.txt') -Encoding UTF8
}
