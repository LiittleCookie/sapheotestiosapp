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

Add-Type -AssemblyName System.Drawing, System.Windows.Forms, UIAutomationClient, UIAutomationTypes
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
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, uint data, IntPtr extra);
  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr w, int attribute, out Rect value, int size);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessageTimeout(IntPtr w, uint message, IntPtr a, string b, uint flags, uint limit, out IntPtr result);
  public static Rect Drawn(IntPtr window) { Rect rect; DwmGetWindowAttribute(window, 9, out rect, Marshal.SizeOf(typeof(Rect))); return rect; }
  public static void ThemeChanged() { IntPtr result; SendMessageTimeout((IntPtr)0xffff, 0x1a, IntPtr.Zero, "ImmersiveColorSet", 2, 2000, out result); }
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

$env:MERJA_LOG = "warn,merja_client=info,merja_desktop=info"
$start = Get-Date
Start-Process $app -RedirectStandardOutput "$Out/merja.log" -RedirectStandardError "$Out/merja-erreurs.log"
# Le tout premier lancement prépare aussi le dossier de WebView2 : long sur ces machines, et dit à part.
Check "fenêtre ouverte" $true (Wait-For 60 { (Window "Merja").Visible })
Say "      premier lancement : montrée après $([math]::Round(((Get-Date) - $start).TotalSeconds, 1)) s"
Start-Sleep -Milliseconds 400
Shot "1-fenetre"
Check "réglages rangés hors du dossier itinérant" $true (Test-Path "$env:LOCALAPPDATA\fr.hugoinformatique.merja")

Start-Process $app
Start-Sleep 4
Check "relancée, elle reste seule" 1 (Processes).Count

# Windows range les nouvelles icônes derrière une flèche. Celle-ci en sort, comme si l'utilisateur l'y avait prise.
function Icon {
  $root = [System.Windows.Automation.AutomationElement]::RootElement
  $all = $root.FindAll([System.Windows.Automation.TreeScope]::Children, [System.Windows.Automation.Condition]::TrueCondition)
  foreach ($bar in $all | Where-Object { $_.Current.ClassName -eq "Shell_TrayWnd" }) {
    $inside = $bar.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
    $found = $inside | Where-Object { $_.Current.AutomationId -eq "NotifyItemIcon" -and $_.Current.Name -like "Merja*" } | Select-Object -First 1
    if ($found) { return $found.Current.BoundingRectangle }
  }
}
function Press($rect) {
  [void][Win]::SetCursorPos([int]($rect.X + $rect.Width / 2), [int]($rect.Y + $rect.Height / 2))
  Start-Sleep -Milliseconds 200
  [Win]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 90; [Win]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
}
Get-ChildItem "HKCU:\Control Panel\NotifyIconSettings" -ErrorAction SilentlyContinue |
  Where-Object { $_.GetValue("ExecutablePath") -like "*merja-desktop.exe" } |
  ForEach-Object { Set-ItemProperty $_.PSPath IsPromoted 1 -Type DWord }
$script:icon = $null
Check "icône dans la zone de notification" $true (Wait-For 10 { $script:icon = Icon; $null -ne $script:icon })
if ($script:icon) {
  Press $script:icon
  Check "un clic ouvre le panneau" $true (Wait-For 5 { (Window "merja-panel").Visible })
  Start-Sleep 2
  Shot "2-panneau"
  $panel = Window "merja-panel"
  Check "il reste ouvert" $true $panel.Visible
  Check "il a le clavier" $panel.Handle ([Win]::GetForegroundWindow())
  $work = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
  # Sans la bordure invisible que Windows garde pour redimensionner.
  $rect = [Win]::Drawn($panel.Handle)
  Say "      panneau de ($($rect.Left), $($rect.Top)) à ($($rect.Right), $($rect.Bottom)), écran utile $work"
  $inside = $rect.Left -ge $work.Left -and $rect.Top -ge $work.Top -and $rect.Right -le $work.Right -and $rect.Bottom -le $work.Bottom
  Check "il tient dans l'écran" $true $inside
  Press $script:icon
  Start-Sleep 1
  Check "un second clic le ferme sans le rouvrir" $false (Window "merja-panel").Visible
  Press $script:icon
  Check "un troisième le rouvre" $true (Wait-For 5 { (Window "merja-panel").Visible })
  Start-Sleep 1
  Start-Process notepad
  Check "une autre application le ferme" $true (Wait-For 5 { -not (Window "merja-panel").Visible })
}

$main = Window "Merja"
[void][Win]::PostMessage($main.Handle, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) # WM_CLOSE
Check "fermer cache la fenêtre" $true (Wait-For 5 { -not (Window "Merja").Visible })
Check "Merja continue dans la zone de notification" 1 (Processes).Count
Start-Process $app
Check "relancée, la fenêtre revient" $true (Wait-For 8 { (Window "Merja").Visible })
Start-Sleep 1
Shot "3-revenue"

# Thème sombre, pour la page comme pour l'icône.
$themes = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"
Set-ItemProperty $themes AppsUseLightTheme 0 -Type DWord
Set-ItemProperty $themes SystemUsesLightTheme 0 -Type DWord
[Win]::ThemeChanged()
Start-Sleep 8
Shot "4-sombre"

Processes | Stop-Process
Check "arrêtée" $true (Wait-For 10 { (Processes).Count -eq 0 })
Start-Sleep 2
$start = Get-Date
Start-Process $app -RedirectStandardOutput "$Out/merja-2.log" -RedirectStandardError "$Out/merja-erreurs-2.log"
$again = Wait-For 60 { (Window "Merja").Visible }
$took = [math]::Round(((Get-Date) - $start).TotalSeconds, 1)
Start-Sleep -Milliseconds 300
Shot "5-second-lancement"
Check "second lancement en moins de 10 s" $true ($again -and $took -lt 10)
Say "      second lancement : montrée après $took s"
Processes | Stop-Process
Get-Content "$Out/merja.log", "$Out/merja-erreurs.log", "$Out/merja-2.log" -ErrorAction SilentlyContinue | Out-Host
if ($script:failed) { exit 1 }
