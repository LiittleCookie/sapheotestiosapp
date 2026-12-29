# Installe Merja sur ce Windows, l'ouvre et relève ce qu'on y voit. Prévu pour une machine jetable de GitHub.
#
#   scripts/prove-windows.ps1 -Bundle <dossier de l'installateur> -Out <dossier des images>
param([Parameter(Mandatory)][string]$Bundle, [string]$Out = "preuve")
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force $Out | Out-Null
$script:failed = $false

function Say($text) { $text | Tee-Object -Append "$Out/releve.txt" | Out-Host }
function Check($what, $expected, $found) {
  if ("$expected" -eq "$found") { Say "OK    $what : $found" }
  else { Say "ECHEC $what : attendu $expected, obtenu $found"; $script:failed = $true }
}

Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class Win {
  [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
  public class Info { public IntPtr Handle; public string Title; public uint Pid; public bool Visible; public Rect Rect; }
  delegate bool Each(IntPtr window, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr data);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr w, StringBuilder text, int size);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr w);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr w, out Rect rect);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr w, uint message, IntPtr a, IntPtr b);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  public static List<Info> All() {
    var found = new List<Info>();
    EnumWindows((window, _) => {
      var text = new StringBuilder(200); GetWindowText(window, text, 200);
      uint pid; GetWindowThreadProcessId(window, out pid); Rect rect; GetWindowRect(window, out rect);
      found.Add(new Info { Handle = window, Title = text.ToString(), Pid = pid, Visible = IsWindowVisible(window), Rect = rect });
      return true;
    }, IntPtr.Zero);
    return found;
  }
}
"@

function Shot($name) {
  $area = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $image = New-Object System.Drawing.Bitmap $area.Width, $area.Height
  [System.Drawing.Graphics]::FromImage($image).CopyFromScreen(0, 0, 0, 0, $image.Size)
  $image.Save((Join-Path (Resolve-Path $Out) "$name.png"))
}
function Processes { @(Get-Process merja-desktop -ErrorAction SilentlyContinue) }
function Window($title) {
  $ids = (Processes).Id
  [Win]::All() | Where-Object { $_.Title -eq $title -and $ids -contains $_.Pid } | Select-Object -First 1
}
function Wait-For($seconds, $test) {
  $end = (Get-Date).AddSeconds($seconds)
  while ((Get-Date) -lt $end) { if (& $test) { return $true }; Start-Sleep -Milliseconds 250 }
  $false
}

$setup = Get-ChildItem $Bundle -Filter *.exe | Select-Object -First 1
Say "Installateur : $($setup.Name), $([math]::Round($setup.Length / 1MB, 1)) Mo"
Start-Process $setup.FullName -ArgumentList "/S" -Wait
$app = "$env:LOCALAPPDATA\Merja\merja-desktop.exe"
Check "installée sans droits d'administrateur" $true (Test-Path $app)
Check "agent Linux livré avec l'app" $true (Test-Path "$env:LOCALAPPDATA\Merja\agent\x86_64")
if (-not (Test-Path $app)) { Get-ChildItem "$env:LOCALAPPDATA\Merja" -Recurse -ErrorAction SilentlyContinue | Out-Host; exit 1 }

# Le panneau s'ouvre seul 25 secondes après le lancement : compilation de débogage.
$env:MERJA_PANEL_AT = "25"
$env:MERJA_LOG = "info"
$start = Get-Date
Start-Process $app -RedirectStandardOutput "$Out/merja.log" -RedirectStandardError "$Out/merja-erreurs.log"
Check "fenêtre ouverte" $true (Wait-For 20 { (Window "Merja").Visible })
Start-Sleep 6
Shot "1-fenetre"
Check "réglages rangés hors du dossier itinérant" $true (Test-Path "$env:LOCALAPPDATA\fr.hugoinformatique.merja")

Remove-Item Env:MERJA_PANEL_AT
Start-Process $app
Start-Sleep 4
Check "relancée, elle reste seule" 1 (Processes).Count

$opened = Wait-For (32 - ((Get-Date) - $start).TotalSeconds) { (Window "merja-panel").Visible }
Check "panneau ouvert" $true $opened
Start-Sleep 1
Shot "2-panneau"
$panel = Window "merja-panel"
if ($panel) {
  $work = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
  $rect = $panel.Rect
  Say "      panneau de ($($rect.Left), $($rect.Top)) à ($($rect.Right), $($rect.Bottom)), écran utile $work"
  $inside = $rect.Left -ge $work.Left -and $rect.Top -ge $work.Top -and $rect.Right -le $work.Right -and $rect.Bottom -le $work.Bottom
  Check "panneau entier dans l'écran" $true $inside
  Check "panneau au premier plan" $panel.Handle ([Win]::GetForegroundWindow())
}

Start-Process notepad
Check "une autre application le ferme" $true (Wait-For 5 { -not (Window "merja-panel").Visible })

$main = Window "Merja"
[void][Win]::PostMessage($main.Handle, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) # WM_CLOSE
Check "fermer cache la fenêtre" $true (Wait-For 5 { -not (Window "Merja").Visible })
Check "Merja continue dans la zone de notification" 1 (Processes).Count
Start-Process $app
Check "relancée, la fenêtre revient" $true (Wait-For 8 { (Window "Merja").Visible })
Shot "3-revenue"

Processes | Stop-Process
Get-Content "$Out/merja.log", "$Out/merja-erreurs.log" -ErrorAction SilentlyContinue | Out-Host
if ($script:failed) { exit 1 }
