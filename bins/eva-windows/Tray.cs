using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Web.Script.Serialization;
using System.Windows.Automation;
using System.Windows.Forms;

sealed partial class Tray : Form {
    [DllImport("user32.dll")] static extern bool RegisterHotKey(IntPtr h, int id, uint modifiers, int key);
    [DllImport("user32.dll")] static extern bool UnregisterHotKey(IntPtr h, int id);
    [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern uint SendInput(uint count, Input[] events, int size);

    // INPUT on x64. The union is sized for MOUSEINPUT even for keyboard events.
    [StructLayout(LayoutKind.Explicit, Size=40)]
    struct Input {
        [FieldOffset(0)] public uint type;
        [FieldOffset(8)] public ushort key;
        [FieldOffset(10)] public ushort scan;
        [FieldOffset(12)] public uint flags;
    }
    readonly Pill pill=new Pill();
    bool latched, waitingLevel;
    int ticks;
    int Hotkey;
    readonly NotifyIcon tray = new NotifyIcon();
    readonly Timer timer = new Timer { Interval = 25 };
    readonly JavaScriptSerializer json = new JavaScriptSerializer {MaxJsonLength=32000000};
    readonly Dictionary<string,string> apps = new Dictionary<string,string>(StringComparer.OrdinalIgnoreCase);
    readonly ToolStripMenuItem state = new ToolStripMenuItem { Enabled=false };
    readonly string home = AppDomain.CurrentDomain.BaseDirectory;
    Process worker;
    bool ready, holding, exiting;
    DateTime deadline;
    IntPtr target;
    AutomationElement field;
    string lastError;

    static void Scan(string dir, Dictionary<string,string> index, int depth) {
        if (depth > 6 || !Directory.Exists(dir)) return;
        try {
            foreach (string file in Directory.GetFiles(dir, "*.lnk")) {
                string name = Path.GetFileNameWithoutExtension(file);
                if (!name.ToLowerInvariant().Contains("uninstall") && !name.ToLowerInvariant().Contains("desinstalar"))
                    index[name] = file;
            }
            foreach (string child in Directory.GetDirectories(dir))
                if ((File.GetAttributes(child) & FileAttributes.ReparsePoint)==0) Scan(child,index,depth+1);
        } catch (UnauthorizedAccessException) {} catch (IOException) {}
    }

    void Status(string text) {
        state.Text = text; pill.State(holding,ready,text);
        tray.Text = "EVA01 · " + text;
        tray.Icon = holding ? Brand.Recording : ready ? Brand.Ready : Brand.Busy;
    }
    void Alert(string text) {
        lastError = text;
        tray.ShowBalloonTip(4500,"EVA01",text,ToolTipIcon.Warning);
    }
    void Launch() {
        ready = false;
        Status("Cargando Canary…");
        var p = new Process();
        p.StartInfo = new ProcessStartInfo(Path.Combine(home,"eva-windows.exe")) {
            WorkingDirectory=home, UseShellExecute=false, CreateNoWindow=true,
            RedirectStandardInput=true, RedirectStandardOutput=true, StandardOutputEncoding=Encoding.UTF8
        };
        p.OutputDataReceived += delegate(object sender, DataReceivedEventArgs e) {
            if (exiting || !IsHandleCreated) return;
            try {
                BeginInvoke((Action)delegate {
                    if (worker!=p || exiting) return;
                    if (e.Data==null) {
                        ready=holding=false;
                        timer.Stop();
                        Status("Motor detenido");
                        Alert(lastError ?? "Reinicia el motor desde el menú de EVA01.");
                    } else {
                        try { Receive(json.Deserialize<Reply>(e.Data)); }
                        catch(Exception ex) { Alert(ex.Message); }
                    }
                });
            } catch (InvalidOperationException) {}
        };
        worker=p;
        p.Start();
        p.BeginOutputReadLine();
        // .NET Framework uses the console code page for StandardInput.
        // Write bytes directly so accented shortcut names survive on every locale.
        Send(json.Serialize(apps.Keys.ToArray()));
    }
    void Send(string line) {
        byte[] data=Encoding.UTF8.GetBytes(line+"\n");
        var stream=worker.StandardInput.BaseStream;
        stream.Write(data,0,data.Length);
        stream.Flush();
    }
    void Stop() {
        timer.Stop();
        holding=ready=false;
        if(worker==null) return;
        var p=worker;
        worker=null;
        if(!p.HasExited) {
            p.StandardInput.Close();
            if(!p.WaitForExit(1200)) p.Kill();
        }
        p.Dispose();
    }
    public sealed class Reply {
        public int level {get;set;}
        public int millis {get;set;}
        public int days {get;set;}
        public bool save {get;set;}
        public string raw {get;set;}
        public string model {get;set;}
        public string device {get;set;}
        public string kind {get;set;}
        public string text {get;set;}
        public string provider {get;set;} public bool confirm {get;set;}
    }

    [DllImport("user32.dll",CharSet=CharSet.Unicode)]
    static extern IntPtr SendMessageTimeout(IntPtr h,uint msg,IntPtr w,string text,uint flags,uint timeout,out IntPtr result);
    static void Inject(string text, ushort key) {
        if(key==0){
            var e=SafeField();
            var name=e.Current.ClassName;
            var h=new IntPtr(e.Current.NativeWindowHandle);
            if(h!=IntPtr.Zero && (name=="Edit" || name.StartsWith("RichEdit",StringComparison.OrdinalIgnoreCase))){
                IntPtr result;
                if(!Automation.Compare(e,SafeField()) || SendMessageTimeout(h,0xC2,new IntPtr(1),text,2,3000,out result)==IntPtr.Zero)
                    throw new InvalidOperationException("El editor no respondió.");
                return;
            }
        }
        var events=new List<Input>();
        foreach(char c in text) {
            if (key==0 && Char.IsControl(c) && c!='\n' && c!='\t') continue;
            var input=new Input { type=1, key=key, scan=key==0 ? c : (ushort)0, flags=key==0 ? 4u : 1u };
            events.Add(input);
            input.flags |= 2;
            events.Add(input);
        }
        if(events.Count==0 || SendInput((uint)events.Count,events.ToArray(),40)!=events.Count)
            throw new InvalidOperationException("Windows no permitió insertar el texto o enviar la tecla.");
    }

    static AutomationElement SafeField() {
        var element=AutomationElement.FocusedElement;
        if (element==null || element.Current.IsPassword)
            throw new InvalidOperationException("Elige un campo de texto que no sea de contraseña.");
        return element;
    }
    void Receive(Reply r) {
        if (r.kind=="level"){waitingLevel=false;if(holding){recorded=r.millis;pill.Level(r.level,r.millis);}return;}
        if (r.kind=="listening") return;
        if (r.kind=="ready" && r.model!=null)InitHistory(r);
        timer.Stop();
        holding=false;
        try {
            if(r.kind=="ready") return;
            if(r.kind=="error") {Alert(r.text);return;}
            if(r.kind=="agent"){Agent(r);return;} if(r.confirm && MessageBox.Show("¿Permitir esta acción?\n"+r.kind+" · "+r.text,"EVA01",
                MessageBoxButtons.YesNo,MessageBoxIcon.Question,MessageBoxDefaultButton.Button2,
                MessageBoxOptions.DefaultDesktopOnly)!=DialogResult.Yes) return;
            switch(r.kind) {
                case "edit": Edit(r.text);break; case "insert": Remember(r);
                    if(GetForegroundWindow()!=target || !Automation.Compare(field,SafeField()))
                        throw new InvalidOperationException("El foco cambió. Se canceló la inserción.");
                    if(new[]{16,17,18,91,92}.Any(k=>GetAsyncKeyState(k)<0))
                        throw new InvalidOperationException("Suelta las teclas modificadoras antes de dictar.");
                    Inject(r.text,0);
                    break;
                case "open":
                    string path;
                    if(!apps.TryGetValue(r.text,out path)) throw new InvalidOperationException("Aplicación desconocida.");
                    Process.Start(new ProcessStartInfo(path){UseShellExecute=true});
                    break;
                case "close":
                    if(target==IntPtr.Zero || GetForegroundWindow()!=target ||
                       AutomationElement.FromHandle(target).Current.Name.IndexOf(r.text,StringComparison.OrdinalIgnoreCase)<0 ||
                       !PostMessage(target,0x10,IntPtr.Zero,IntPtr.Zero))
                        throw new InvalidOperationException("Solo se puede cerrar la ventana activa si coincide con la aplicación.");
                    break;
                case "search":
                    OpenWeb("https://www.google.com/search?q="+Uri.EscapeDataString(r.text));
                    break;
                case "url": OpenWeb(r.text); break;
                case "media":
                    switch(r.text.Split(':')[0]) {
                        case "pausar": case "reproducir": Inject(" ",0xB3); break;
                        case "siguiente": Inject(" ",0xB0); break;
                        case "anterior": Inject(" ",0xB1); break;
                        default: Alert("Control multimedia no disponible."); break;
                    }
                    break;
                default: Alert("Respuesta desconocida del motor."); break;
            }
        } finally {
            field=null;
            ready=!editing;
            if(ready)Status(ReadyMessage);
        }
    }
    static void OpenWeb(string value) {
        Uri url;
        if(!value.Contains("://")) value="https://"+value;
        if(!Uri.TryCreate(value,UriKind.Absolute,out url) ||
           (url.Scheme!="https" && url.Scheme!="http") || url.UserInfo.Length!=0)
            throw new InvalidOperationException("Dirección web no válida.");
        Process.Start(new ProcessStartInfo(url.AbsoluteUri){UseShellExecute=true});
    }
    void BeginCapture(bool click){
        if(!ready || holding || editing)return;
        reactions.Dismiss();
        try {
            target=GetForegroundWindow();
            field=SafeField();
            string app="";
            try{using(var proc=Process.GetProcessById(field.Current.ProcessId)){app=proc.ProcessName;}}catch(ArgumentException){}
            Send("start "+app);
            latched=click; holding=true;ready=false;
            ticks=recorded=0;waitingLevel=false;
            deadline=DateTime.UtcNow.AddMinutes(5);
            Status("Escuchando · Esc cancela");
            timer.Start();
        } catch(Exception ex) {Alert(ex.Message);}
    }
    protected override void WndProc(ref Message m) {
        if(m.Msg==0x312 && m.WParam.ToInt32()==shortcutId && Hotkey!=0)BeginCapture(false);
        base.WndProc(ref m);
    }
    void FinishCapture(bool cancel){
        if(!holding)return;
        timer.Stop();holding=false;latched=false;
        Status(cancel?"Cancelando…":"Transcribiendo…");
        try {Send(cancel?"cancel":"stop");} catch(Exception ex) {Alert(ex.Message);}
    }
    void Poll(object sender,EventArgs e) {
        bool cancel=GetAsyncKeyState(27)<0;
        if(cancel || DateTime.UtcNow>=deadline || (!latched && GetAsyncKeyState(Hotkey)>=0)){
            FinishCapture(cancel);return;
        }
        if(++ticks%3==0 && !waitingLevel){
            try{waitingLevel=true;Send("level");}catch(Exception){FinishCapture(true);}
        }
    }
    Tray() {
        Icon=Brand.App;LoadShortcut();
        timer.Tick+=Poll;
        var menu=new ContextMenuStrip{ShowImageMargin=true,Font=new Font("Segoe UI",10)};
        if(!SystemInformation.HighContrast)menu.Renderer=new GlassMenu();
        state.Image=Brand.Ready.ToBitmap();menu.Items.Add(state); menu.Items.Add("Cambiar atajo…",null,delegate{ChooseShortcut();});
        var recent=new ToolStripMenuItem("Últimos dictados · copiar");
        recent.DropDown.Renderer=menu.Renderer;recent.DropDownItems.Add("Cargando…");
        recent.DropDownOpening+=delegate{Recent(recent);};
        menu.Items.Add("Reacciones rápidas",new Bitmap(Brand.Tile(2),16,16),delegate{ShowReactions(false);});
        menu.Items.Add(recent);
        menu.Items.Add("Panel e historial",null,delegate{ShowPanel();});
        menu.Items.Add("Esto salió mal (último dictado)",null,delegate{FlagLast();});
        menu.Items.Add(new ToolStripSeparator());
        pill.Toggle=delegate{if(holding)FinishCapture(false);else BeginCapture(true);};
        pill.History=ShowPanel;
        pill.Reactions=delegate{ShowReactions(true);};
        tray.MouseClick+=delegate(object source,MouseEventArgs e){if(e.Button==MouseButtons.Left)ShowPanel();};
        pill.Show();
        menu.Items.Add("Reiniciar motor",null,delegate {Stop();lastError=null;Launch();});
        menu.Items.Add("Permisos del micrófono",null,delegate {Process.Start("ms-settings:privacy-microphone");});
        menu.Items.Add("Último aviso",null,delegate {MessageBox.Show(lastError??"Sin avisos","EVA01");});
        menu.Items.Add("Salir",null,delegate {Application.ExitThread();});
        tray.ContextMenuStrip=menu;
        Status("Iniciando…");
        tray.Visible=true;
        apps["Calculadora"]=Path.Combine(Environment.SystemDirectory,"calc.exe");
        apps["Bloc de notas"]=Path.Combine(Environment.SystemDirectory,"notepad.exe");
        Scan(Environment.GetFolderPath(Environment.SpecialFolder.CommonPrograms),apps,0);
        Scan(Environment.GetFolderPath(Environment.SpecialFolder.Programs),apps,0);
        Launch();
    }
    protected override void Dispose(bool disposing) {
        if(disposing && !exiting) {
            exiting=true;
            if(shortcutId!=0)UnregisterHotKey(Handle,shortcutId);
            reactions.Dispose();pill.Dispose();if(panel!=null)panel.Close();tray.Visible=false;
            tray.Dispose();
            Stop();
            timer.Dispose();
        }
        base.Dispose(disposing);
    }
    [STAThread] static void Main() {
        bool first;
        using(var mutex=new System.Threading.Mutex(true,@"Local\EVA01.Windows",out first)) {
            if(!first) return;
            Application.EnableVisualStyles();
            try {using(var app=new Tray()) Application.Run();}
            catch(Exception ex) {MessageBox.Show(ex.Message,"EVA01");}
        }
    }
}
