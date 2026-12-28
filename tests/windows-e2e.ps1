# End-to-end check of the Windows backend. Opens a small window, types into it
# with real key events and compares the text. Raskladka runs with a temporary
# configuration that switches it off in every other application.
# Do not touch the keyboard and mouse for about 40 seconds. A copy of the program
# that is already running does not matter: this one has its own data folder.
param([string]$Exe = "$PSScriptRoot\..\dist\raskladka.exe", [string]$Pictures)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$dir = Join-Path ([IO.Path]::GetTempPath()) ("raskladka-e2e-" + [guid]::NewGuid())
New-Item -ItemType Directory $dir | Out-Null
$self = (Get-Process -Id $PID).ProcessName
[IO.File]::WriteAllText("$dir\config.ini", "[apps]`n$self = auto`n* = off`n")
$env:RASKLADKA_DIR = $dir

Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices;
using System.Threading; using System.Windows.Forms; using System.Diagnostics;
public class E2E : Form {
  [StructLayout(LayoutKind.Sequential)] struct KI { public ushort vk, scan; public uint flags, time; public UIntPtr extra; }
  [StructLayout(LayoutKind.Sequential)] struct IN { public uint type; public KI ki; public long pad; }
  [DllImport("user32.dll")] static extern uint SendInput(uint n, IN[] i, int size);
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] static extern uint MapVirtualKey(uint c, uint t);
  [DllImport("user32.dll")] static extern IntPtr GetKeyboardLayout(uint t);
  [DllImport("user32.dll")] static extern int GetKeyboardLayoutList(int n, IntPtr[] l);
  [DllImport("user32.dll")] static extern IntPtr ActivateKeyboardLayout(IntPtr h, uint f);
  [DllImport("user32.dll")] static extern short VkKeyScanEx(char c, IntPtr h);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, IntPtr p);
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a, uint b, bool on);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string c, string n);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, int[] r);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "SendMessageW")] static extern IntPtr SendText(IntPtr h, uint m, IntPtr w, string l);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);
  [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr h, int id);
  [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);
  public string Pictures;
  // Windows of the copy under test have the name of its data folder in the class.
  IntPtr Own(string c) { return FindWindow(c + "-" + System.IO.Path.GetFileName(Dir), null); }
  IntPtr Wait(string c) { for (int i = 0; i < 60; i++) { var h = Own(c); if (h != IntPtr.Zero && IsWindowVisible(h)) { Thread.Sleep(250); return h; } Thread.Sleep(50); } return IntPtr.Zero; }
  string Title(IntPtr h) { var b = new System.Text.StringBuilder(500); GetWindowText(h, b, 500); return b.ToString(); }
  string Config(string file) { return System.IO.File.ReadAllText(Dir + "\\" + file); }
  // Only the window itself is drawn, never the screen behind it.
  void Picture(IntPtr h, string name) {
    if (Pictures == null) return;
    var old = SetThreadDpiAwarenessContext((IntPtr)(-4));
    var r = new int[4]; GetWindowRect(h, r);
    using (var b = new System.Drawing.Bitmap(r[2] - r[0], r[3] - r[1])) {
      using (var g = System.Drawing.Graphics.FromImage(b)) { var dc = g.GetHdc(); PrintWindow(h, dc, 2); g.ReleaseHdc(dc); }
      b.Save(Pictures + "\\" + name + ".png");
    }
    SetThreadDpiAwarenessContext(old);
  }
  void Mouse(int x, int y, uint down) {
    SetCursorPos(x, y); Thread.Sleep(60); mouse_event(down, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(40);
    mouse_event(down * 2, 0, 0, 0, UIntPtr.Zero); Thread.Sleep(60);
  }
  // Settings window: page by number, then a control by its place on the page.
  IntPtr OpenSettings(int page) {
    var h = Own("RaskladkaSettings");
    if (h == IntPtr.Zero) { Pick(5, 0); h = Wait("RaskladkaSettings"); }
    if (h == IntPtr.Zero) throw new Exception("the settings window did not open");
    SendMessage(h, 0x800C, (IntPtr)page, IntPtr.Zero); Thread.Sleep(150);
    return h;
  }
  void Press(IntPtr h, int item) { SendMessage(GetDlgItem(h, 100 + item), 0xF5, IntPtr.Zero, IntPtr.Zero); Thread.Sleep(200); }
  void Back() { Ui(() => { SetForegroundWindow(Handle); Activate(); return 0; }); Thread.Sleep(250); }
  void CloseSettings() { PostMessage(Own("RaskladkaSettings"), 0x10, IntPtr.Zero, IntPtr.Zero); Thread.Sleep(400); Back(); }
  [DllImport("user32.dll")] static extern bool AllowSetForegroundWindow(uint pid);
  bool MenuOpen() { var h = FindWindow("#32768", null); return h != IntPtr.Zero && IsWindowVisible(h); }
  void MenuKey(ushort vk) {
    if (!MenuOpen()) throw new Exception("the tray menu is not open");
    Key(vk, false); Thread.Sleep(12); Key(vk, true); Thread.Sleep(150);
  }
  [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
  [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
  // Opens the tray menu and picks a line by number (separators count),
  // optionally line `sub` (from 1) of its submenu.
  void Pick(int line, int sub) {
    // A real click on the icon would give the right to take the focus.
    uint pid; GetWindowThreadProcessId2(Own("RaskladkaWindow"), out pid); AllowSetForegroundWindow(pid);
    PostMessage(Own("RaskladkaWindow"), 0x8001, IntPtr.Zero, (IntPtr)0x205);
    for (int i = 0; i < 40 && !MenuOpen(); i++) Thread.Sleep(50);
    Thread.Sleep(300);
    var menu = FindWindow("#32768", null);
    Picture(menu, "menu");
    PostMessage(menu, 0x1E5, (IntPtr)line, IntPtr.Zero); Thread.Sleep(100); // MN_SELECTITEM
    if (sub > 0) { MenuKey(0x27); for (int i = 1; i < sub; i++) MenuKey(0x28); }
    MenuKey(0x0D); Thread.Sleep(300);
    for (int i = 0; i < 4 && MenuOpen(); i++) MenuKey(0x1B);
    Ui(() => { SetForegroundWindow(Handle); Activate(); return 0; }); Thread.Sleep(250);
  }
  TextBox box = new TextBox { Multiline = true, AcceptsTab = false, Dock = DockStyle.Fill };
  TextBox secret = new TextBox { UseSystemPasswordChar = true, Dock = DockStyle.Bottom };
  IntPtr en, ru; public List<string> Log = new List<string>(); public int Failed; public string Dir;
  public E2E() { Text = "Raskladka e2e"; Width = 500; Height = 200; TopMost = true; Controls.Add(box); Controls.Add(secret); }
  static void Key(ushort vk, bool up) {
    var i = new IN[1]; i[0].type = 1; i[0].ki.vk = vk; i[0].ki.scan = (ushort)MapVirtualKey(vk, 0); i[0].ki.flags = up ? 2u : 0u;
    SendInput(1, i, Marshal.SizeOf(typeof(IN)));
  }
  static string Front() {
    uint pid; GetWindowThreadProcessId2(GetForegroundWindow(), out pid);
    try { return Process.GetProcessById((int)pid).ProcessName; } catch { return "nothing"; }
  }
  [DllImport("user32.dll", EntryPoint = "GetWindowThreadProcessId")] static extern uint GetWindowThreadProcessId2(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern bool GetLastInputInfo(uint[] i);
  public static double IdleSeconds() { var i = new uint[] { 8, 0 }; GetLastInputInfo(i); return unchecked((uint)Environment.TickCount - i[1]) / 1000.0; }
  // Zoom, then full screen: a presentation, a film or a game.
  [DllImport("shell32.dll")] static extern int SHQueryUserNotificationState(out int state);
  public static bool Meeting() {
    foreach (var c in new[] { "ConfMultiTabContentWndClass", "ZPContentViewWndClass" }) if (FindWindow(c, null) != IntPtr.Zero) return true;
    int state; return SHQueryUserNotificationState(out state) == 0 && state >= 2 && state <= 4;
  }
  T Ui<T>(Func<T> f) { return (T)Invoke(f); }
  void Tap(ushort vk, params ushort[] mods) {
    if (GetForegroundWindow() != Ui(() => Handle)) throw new Exception("test window lost the focus to " + Front() + ", aborted");
    foreach (var m in mods) Key(m, false);
    Key(vk, false); Thread.Sleep(12); Key(vk, true);
    foreach (var m in mods) Key(m, true);
    Thread.Sleep(25);
  }
  // Presses the keys that give `s` on a US keyboard, whatever the layout is.
  void Type(string s) {
    foreach (char c in s) {
      if (c == '\n') { Tap(0x0D); continue; }
      short k = VkKeyScanEx(c, en);
      if ((k & 0x100) != 0) Tap((ushort)(k & 0xff), 0x10); else Tap((ushort)(k & 0xff));
    }
    Thread.Sleep(120);
  }
  void Start(TextBox t, IntPtr layout) {
    Ui(() => { secret.Clear(); box.Clear(); (t == box ? secret : box).Focus(); t.Focus(); ActivateKeyboardLayout(layout, 0); return 0; });
    Thread.Sleep(300);
  }
  string Lang() { return Ui(() => ((long)GetKeyboardLayout(0) & 0x3ff) == 0x19 ? "ru" : "en"); }
  void Check(string name, string got, string want) {
    bool ok = got == want; if (!ok) Failed++;
    Log.Add((ok ? "ok    " : "FAIL  ") + name + (ok ? "" : ": want <" + want + "> got <" + got + ">").Replace("\r\n", "\\n"));
  }
  string Body { get { return Ui(() => box.Text); } }
  void Run() {
    var l = new IntPtr[32]; int n = GetKeyboardLayoutList(32, l);
    for (int i = 0; i < n; i++) { long id = (long)l[i] & 0x3ff; if (id == 0x19) ru = l[i]; if (id == 9) en = l[i]; }
    if (ru == IntPtr.Zero || en == IntPtr.Zero) throw new Exception("both Russian and English layouts must be installed");
    IntPtr old = Ui(() => GetKeyboardLayout(0));
    string clip = Ui(() => Clipboard.ContainsText() ? Clipboard.GetText() : null);
    bool clipUsable = Ui(() => clip != null || Clipboard.GetDataObject() == null || Clipboard.GetDataObject().GetFormats().Length == 0);
    try {
      Start(box, en); Type("ghbdtn "); Check("wrong layout", Body, "привет "); Check("layout switched", Lang(), "ru");
      Type("rfr ltkf "); Check("goes on in Russian", Body, "привет как дела ");
      Start(box, en); Type("ghbdtn? xt rfr "); Check("phrase from the spec", Body, "привет, че как ");
      Start(box, en); Type("privet 4e kak "); Check("translit", Body, "привет че как "); Check("layout kept", Lang(), "en");
      Start(box, en); Type("npubeT kak 9eJ|a? "); Check("look-alikes", Body, "привет как дела? ");
      Start(box, ru); Type("hello world "); Check("English in Russian layout", Body, "hello world "); Check("layout switched back", Lang(), "en");
      Start(box, en); Type("privet kak dela\n"); Check("before Enter", Body, "привет как дела\r\n");
      Start(box, en); Type("hello my friend how are you "); Check("English untouched", Body, "hello my friend how are you ");
      Start(box, en); Type("git commit privet "); Check("command untouched", Body, "git commit privet ");
      Start(box, en); Type("https://ghbdtn.com/rfr "); Check("address untouched", Body, "https://ghbdtn.com/rfr ");
      Start(secret, en); Type("ghbdtn rfr "); Check("password field untouched", Ui(() => secret.Text), "ghbdtn rfr ");
      Start(box, en); Type("ghbdtn"); Tap(0x13); Thread.Sleep(80); Check("hotkey converts", Body, "привет");
      Start(box, en); Type("ghbdtn "); Tap(0x13); Thread.Sleep(80); Check("hotkey undoes", Body, "ghbdtn ");
      Tap(0x41, 0x11, 0x12); // automatic correction off
      Start(box, en); Type("rjulf ns "); Check("switched off", Body, "rjulf ns "); Type("ghbltim"); Tap(0x58, 0x11, 0x12); Thread.Sleep(120); Check("phrase hotkey with Ctrl+Alt", Body, "когда ты придешь"); Tap(0x41, 0x11, 0x12);
      Start(box, en); Type("ghbdtn"); Ui(() => { box.Text = "abc"; box.SelectionStart = 3; return 0; });
      Tap(0x25); Tap(0x13); Thread.Sleep(80); Check("nothing after cursor movement", Body, "abc");
      Start(box, ru); Type("xbcnsq ghnrjk ;nj bynthtcyj "); Check("typos of neighbouring keys", Body, "чистый прикол это интересно ");
      Start(box, ru); Type("djn cgbcjr: hfp ldf "); Check("colon typed as a letter", Body, "вот список: раз два ");
      Start(box, en); Type("privet \"ghbdtn rfr\" poka "); Check("quotes untouched", Body, "привет \"ghbdtn rfr\" пока ");

      var w = OpenSettings(0);
      Press(w, 3); Back(); // translit off
      Start(box, en); Type("privet kak dela "); Check("settings: translit off", Body, "privet kak dela ");
      Start(box, en); Type("cgfcb,j "); Check("settings: layout still on", Body, "спасибо ");
      OpenSettings(6); Back();
      SendText(GetDlgItem(w, 104), 0x0C, IntPtr.Zero, "Чаты"); Press(w, 5);
      Check("settings: new profile", Config("profile.txt"), "Чаты");
      SendMessage(w, 0x800C, IntPtr.Zero, IntPtr.Zero); Press(w, 3); Picture(w, "settings"); Back();
      Start(box, en); Type("privet kak dela "); Check("profile: translit on", Body, "привет как дела ");
      Pick(2, 2); // profiles: main, chats
      Start(box, en); Type("privet kak dela "); Check("menu: the other profile", Body, "привет как дела ");
      Pick(2, 1);
      Start(box, en); Type("privet kak dela "); Check("menu: the main profile", Body, "privet kak dela ");
      SendMessage(w, 0x800C, IntPtr.Zero, IntPtr.Zero); Press(w, 3); Back(); // translit on again

      SendMessage(w, 0x800C, (IntPtr)2, IntPtr.Zero); Thread.Sleep(300);
      var list = GetDlgItem(w, 102); bool found = false;
      for (int k = 0; k < (int)SendMessage(list, 0x18B, IntPtr.Zero, IntPtr.Zero) && !found; k++) {
        SendMessage(list, 0x186, (IntPtr)k, IntPtr.Zero); SendMessage(w, 0x111, (IntPtr)(0x10000 | 102), list);
        Press(w, 6); found = Config("config.ini").Contains(Process.GetCurrentProcess().ProcessName.ToLower() + " = off");
        if (!found) Press(w, 3); // not this one: back to the default
      }
      Check("settings: this program is listed", found.ToString(), "True");
      Start(box, en); Type("cgfcb,j "); Check("settings: off in this program", Body, "cgfcb,j ");
      Press(w, 4); Back();
      Start(box, en); Type("cgfcb,j "); Check("settings: on in this program", Body, "спасибо ");

      SendMessage(w, 0x800C, (IntPtr)4, IntPtr.Zero); SetForegroundWindow(w); Thread.Sleep(200);
      PostMessage(GetDlgItem(w, 105), 0xF5, IntPtr.Zero, IntPtr.Zero); Thread.Sleep(300);
      if (GetForegroundWindow() == w) {
        Key(0x78, false); Thread.Sleep(20); Key(0x78, true); Thread.Sleep(300);
        Check("settings: new hotkey", Config("config.ini").Contains("convert_last = Pause, F9").ToString(), "True"); Back();
        Start(box, en); Type("ghbdtn"); Tap(0x78); Thread.Sleep(80); Check("new hotkey converts", Body, "привет");
      } else Log.Add("skip  hotkey capture: the settings window could not get the focus");
      CloseSettings(); Check("settings closed", (Own("RaskladkaSettings") == IntPtr.Zero).ToString(), "True");

      Pick(3, 3); // this application: off
      Start(box, en); Type("cgfcb,j "); Check("menu: off in this application", Body, "cgfcb,j ");
      Pick(3, 1); // automatic
      Start(box, en); Type("cgfcb,j "); Check("menu: on in this application", Body, "спасибо ");
      System.IO.File.WriteAllText(Dir + "\\words.txt", "флумбрика\n");
      Start(secret, en); Type("a"); // the files are looked at when the focus changes
      Start(box, en); Type("nasha flumbrika "); Check("own word without restart", Body, "наша флумбрика ");
      var pos = Cursor.Position;
      Start(box, en); var at = Ui(() => { box.Text = "ghbdtn rfr cfv"; box.SelectAll(); return box.PointToScreen(new System.Drawing.Point(40, 8)); });
      Mouse(at.X, at.Y, 0x8); // right button
      var bubble = Wait("RaskladkaBubble");
      Check("right click shows the reading", bubble == IntPtr.Zero ? "" : Title(bubble), "привет как сам"); Check("the menu is there, too", MenuOpen().ToString(), "True");
      if (bubble != IntPtr.Zero) Picture(bubble, "bubble");
      if (MenuOpen()) MenuKey(0x1B);
      Cursor.Position = pos;
      if (clipUsable) {
        Start(box, en); Ui(() => { box.Text = "ghbdtn rfr cfv"; box.SelectAll(); return 0; }); Mouse(at.X, at.Y, 0x8); bubble = Wait("RaskladkaBubble");
        Start(box, en); Ui(() => { box.Text = "ghbdtn vbh"; box.SelectAll(); return 0; });
        Tap(0x43, 0x11, 0x12); Thread.Sleep(900); Check("selection", Body, "привет мир");
        Check("clipboard restored", Ui(() => Clipboard.ContainsText() ? Clipboard.GetText() : null) ?? "", clip ?? "");
        var r = new int[4]; GetWindowRect(bubble, r); Cursor.Position = pos;
        if (bubble != IntPtr.Zero) {
          Mouse((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, 0x2); Thread.Sleep(200);
          Check("a click copies it", Ui(() => Clipboard.GetText()), "привет как сам"); Check("the menu has closed", MenuOpen().ToString(), "False");
          Thread.Sleep(1100); Check("the reading has gone", (Own("RaskladkaBubble") == IntPtr.Zero).ToString(), "True");
        }
        if (MenuOpen()) MenuKey(0x1B);
        Ui(() => { Clipboard.SetText("cgfcb,j pf gjvjom"); return 0; });
        bubble = Wait("RaskladkaBubble"); Check("copied text is read", bubble == IntPtr.Zero ? "" : Title(bubble), "спасибо за помощь");
        Ui(() => { Clipboard.SetText("let total = price * count;"); return 0; }); Thread.Sleep(300);
        Start(box, en); Type("a"); Thread.Sleep(100); Check("nothing for ordinary text", (Own("RaskladkaBubble") == IntPtr.Zero).ToString(), "True");
        Ui(() => { box.Text = "yt cfv"; box.SelectAll(); return 0; }); Tap(0x56, 0x11, 0x12); bubble = Wait("RaskladkaBubble");
        Check("hotkey shows the reading", bubble == IntPtr.Zero ? "" : Title(bubble), "не сам"); Check("and changes nothing", Body, "yt cfv");
        Cursor.Position = pos;
      } else Log.Add("skip  selection: the clipboard holds a picture or files");
    } finally { Ui(() => { ActivateKeyboardLayout(old, 0); if (clip != null) Clipboard.SetText(clip); else if (clipUsable) Clipboard.Clear(); return 0; }); if (Own("RaskladkaSettings") != IntPtr.Zero) PostMessage(Own("RaskladkaSettings"), 0x10, IntPtr.Zero, IntPtr.Zero); }
  }
  protected override void OnShown(EventArgs e) {
    base.OnShown(e);
    uint fg = GetWindowThreadProcessId(GetForegroundWindow(), IntPtr.Zero), me = GetCurrentThreadId();
    AttachThreadInput(me, fg, true); SetForegroundWindow(Handle); Activate(); AttachThreadInput(me, fg, false);
    new Thread(() => {
      Thread.Sleep(500);
      try { Run(); } catch (Exception x) { Failed++; Log.Add("ERROR " + x.Message); }
      BeginInvoke(new Action(Close));
    }) { IsBackground = true }.Start();
  }
}
'@
# Somebody in a call does not touch the keyboard either: a microphone or a camera
# in use, or an open meeting window (one may just listen), means that this
# computer is busy, however long it has been idle.
function Test-Call {
  if ([E2E]::Meeting()) { return $true }
  $root = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore'
  foreach ($device in 'microphone', 'webcam') {
    foreach ($key in Get-ChildItem "$root\$device" -Recurse -ErrorAction SilentlyContinue) {
      if ($key.GetValue('LastUsedTimeStart') -and $key.GetValue('LastUsedTimeStop') -eq 0) { return $true }
    }
  }
  $false
}
# Do not get in the way of somebody working at this computer.
$deadline = (Get-Date).AddMinutes(8)
while (([E2E]::IdleSeconds() -lt 25 -or (Test-Call)) -and (Get-Date) -lt $deadline) { Start-Sleep 2 }
if ([E2E]::IdleSeconds() -lt 25 -or (Test-Call)) { "somebody is using this computer, try later"; Remove-Item -Recurse -Force $dir; exit 99 }
"idle for {0:N0} s, starting" -f [E2E]::IdleSeconds()
$p = Start-Process -FilePath $Exe -ArgumentList run -PassThru -WindowStyle Hidden -RedirectStandardError "$dir\errors.txt"
Start-Sleep -Milliseconds 1200
try {
  if ($p.HasExited) { throw "raskladka did not start, exit code $($p.ExitCode)" }
  $form = New-Object E2E
  $form.Dir = $dir
  if ($Pictures) { $form.Pictures = $Pictures }
  [System.Windows.Forms.Application]::Run($form)
  $form.Log
  $p.Refresh()
  $errors = Get-Content "$dir\errors.txt" -Encoding UTF8 -ErrorAction SilentlyContinue
  if ($errors) { "errors:"; $errors }
  if ($p.HasExited) { "ERROR the program has stopped, exit code $($p.ExitCode)"; $form.Failed++ }
  "process: {0:N1} MB private, {1:N1} MB working set, {2:N0} ms CPU" -f ($p.PrivateMemorySize64/1MB), ($p.WorkingSet64/1MB), $p.TotalProcessorTime.TotalMilliseconds
  "config.ini:"; Get-Content "$dir\config.ini" -Encoding UTF8
  "memory.tsv:"; Get-Content "$dir\memory.tsv" -Encoding UTF8 -ErrorAction SilentlyContinue
} finally {
  if (-not $p.HasExited) { Stop-Process -Id $p.Id }
  Remove-Item -Recurse -Force $dir
}
exit $form.Failed
