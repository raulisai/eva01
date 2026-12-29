using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Text;
using System.Threading;
using System.Web.Script.Serialization;
using System.Windows.Forms;

// The window half of EVA01 on Windows: it draws the pill at the bottom of the
// screen and says what was clicked. What to draw is decided by EVA01.exe,
// which starts this program and talks to it in JSON, a line at a time.
sealed class Island : ApplicationContext {
    public sealed class Option {
        public string label {get;set;}
        public string shortcut {get;set;}
        public bool primary {get;set;}
    }
    public sealed class Order {
        public string type {get;set;}
        public string text {get;set;}
        public string tone {get;set;}
        public string activity {get;set;}
        public int ms {get;set;}
        public string icon {get;set;}
        public string app {get;set;}
        public List<Option> choices {get;set;}
        public bool ready {get;set;}
        public string status {get;set;}
    }
    readonly Pill pill=new Pill();
    readonly ReactionPicker reactions=new ReactionPicker();
    readonly JavaScriptSerializer json=new JavaScriptSerializer();
    readonly Stream output=Console.OpenStandardOutput();

    Island(bool demo){
        pill.Toggle=delegate{Say("toggle",true);};
        pill.Cancel=delegate{Say("cancel",true);};
        pill.Choose=delegate(int index){Say("choice",index);};
        pill.History=delegate{Say("panel","historial");};
        pill.Reactions=delegate{ShowReactions(true);};
        pill.Show();
        if(demo){new Demo(pill);return;}
        var reader=new Thread(Read){IsBackground=true};
        reader.Start();
    }
    void Say(string key,object value){
        var line=Encoding.UTF8.GetBytes(json.Serialize(new Dictionary<string,object>{{key,value}})+"\n");
        try{output.Write(line,0,line.Length);output.Flush();}catch(IOException){ExitThread();}
    }
    // Ends with the app: when EVA01.exe goes, however it goes, its end of the
    // pipe closes.
    void Read(){
        try{
            using(var input=new StreamReader(Console.OpenStandardInput(),new UTF8Encoding(false))){
                string line;
                while((line=input.ReadLine())!=null){
                    Order order;
                    try{order=new JavaScriptSerializer().Deserialize<Order>(line);}catch(Exception){continue;}
                    if(order!=null)pill.BeginInvoke((Action)delegate{Obey(order);});
                }
            }
            pill.BeginInvoke((Action)ExitThread);
        }catch(InvalidOperationException){}catch(IOException){Environment.Exit(0);}
    }
    void Obey(Order order){
        switch(order.type){
            case "content": reactions.Dismiss();pill.Content(order);break;
            case "hide": pill.Content(null);break;
            case "idle": pill.Idle(order.ready,order.status);break;
            case "reactions": ShowReactions(false);break;
        }
    }
    void ShowReactions(bool direct){
        if(reactions.Visible){reactions.Dismiss();return;}
        reactions.Pick=delegate(int index,bool image){
            if(!image){Say(direct?"insert":"copy",ReactionPicker.Symbols[index]);return;}
            try{Brand.CopyImage(index);Say("notice","Imagen copiada · Ctrl + V para pegar");}
            catch(System.Runtime.InteropServices.ExternalException){Say("notice","El portapapeles está ocupado; inténtalo otra vez.");}
        };
        reactions.Open(pill.Bounds,direct);
    }
    protected override void Dispose(bool disposing){
        if(disposing){reactions.Dispose();pill.Dispose();}
        base.Dispose(disposing);
    }
    [STAThread] static void Main(string[] args){
        Application.EnableVisualStyles();
        if(args.Length==2 && args[0]=="--shots"){Demo.Shots(args[1]);return;}
        using(var island=new Island(args.Length==1 && args[0]=="--demo"))Application.Run(island);
    }
}

// Every state the pill can show, one after another (--demo) or as pictures
// (--shots folder), without the rest of the app.
sealed class Demo {
    static Island.Order Of(string text,string tone,string activity,string icon=null){
        return new Island.Order{type="content",text=text,tone=tone,activity=activity,icon=icon,ms=120};
    }
    static List<Island.Order> States(){
        var question=Of("¿Quisiste decir Brave Browser?\nabrir la aplicación","ask","none");
        question.choices=new List<Island.Option>{new Island.Option{label="Sí",shortcut="Ctrl + Enter",primary=true},new Island.Option{label="No",shortcut="Esc"}};
        var kept=Of("No hay dónde pegar\nEste es un dictado que no encontró un campo de texto donde caer","neutral","none");
        kept.choices=new List<Island.Option>{new Island.Option{label="Copiar",primary=true},new Island.Option{label="Cerrar"}};
        return new List<Island.Order>{null,Of("","neutral","listening"),Of("Eva","command","listening"),Of("","neutral","thinking"),
            Of("Eva","command","thinking"),Of("Abriendo Spotify","command","executing","sparkles"),Of("Buscando el clima de mañana","command","thinking","magnifyingglass"),
            Of("","neutral","sending","arrow.up"),question,kept,Of("✓ Abrí YouTube","ok","none","globe"),
            Of("No encontré ninguna aplicación con ese nombre en este equipo","error","none"),Of("¿Algo más?","neutral","none","mic")};
    }
    readonly System.Windows.Forms.Timer next=new System.Windows.Forms.Timer{Interval=2200};
    public Demo(Pill pill){
        int i=0;var states=States();
        pill.Idle(true,"Demostración");
        next.Tick+=delegate{pill.Content(states[i++%states.Count]);};
        next.Start();
    }
    public static void Shots(string folder){
        Directory.CreateDirectory(folder);
        int i=0;
        using(var picker=new ReactionPicker())using(var frame=picker.DrawFrame())frame.Save(Path.Combine(folder,"99.png"));
        using(var pill=new Pill()){
            pill.Idle(true,"Listo");
            foreach(var state in States()){
                pill.Content(state);pill.Settle();
                // While listening, also the drops on their way out.
                foreach(float drops in state!=null && state.activity=="listening"?new[]{0f,0.35f,0.65f,1f}:new[]{0f}){
                    pill.Spread(drops);
                    using(var frame=pill.DrawFrame())
                    using(var shot=new Bitmap(frame.Width+40,frame.Height+40)){
                        using(var g=Graphics.FromImage(shot)){g.Clear(Color.FromArgb(122,140,150));g.DrawImage(frame,20,20,frame.Width,frame.Height);}
                        shot.Save(Path.Combine(folder,(i++).ToString("00")+".png"));
                    }
                }
            }
        }
    }
}
