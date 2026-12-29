using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Windows.Forms;

// The pill: a small wave while nothing happens, and what EVA is doing the rest
// of the time — the voice bars, a message, a question with its buttons.
sealed class Pill : Form {
    public Action Toggle,History,Reactions;
    public Action<int> Choose;
    const int Rest=250;
    static readonly Dictionary<string,string> Glyphs=new Dictionary<string,string>{
        {"arrow.up","\uE74A"},{"bolt.fill","\uE945"},{"bubble.left","\uE8BD"},{"doc.on.clipboard","\uE8C8"},{"globe","\uE774"},
        {"hand.wave","\uE76E"},{"magnifyingglass","\uE721"},{"mic","\uE720"},{"pencil","\uE70F"},{"sparkles","\uE735"},
        {"text.cursor","\uE8AC"},{"waveform","\uE9D9"}};
    readonly float[] bars=new float[13], target=new float[13];
    readonly ToolTip hint=new ToolTip();
    readonly Timer frames=new Timer{Interval=16};
    readonly Stopwatch clock=Stopwatch.StartNew();
    readonly Font bold=new Font("Segoe UI",9f,FontStyle.Bold), plain=new Font("Segoe UI",9f), symbols=new Font("Segoe MDL2 Assets",13f);
    readonly Microphone microphone=new Microphone();
    Island.Order shown;
    Bitmap picture;
    string pictureName;
    bool ready,hover;
    string status="Iniciando…";
    // Where the size comes from and goes to, and when each thing began.
    SizeF from=new SizeF(46,16),now=new SizeF(46,16),goal=new SizeF(46,16);
    long resizeAt,contentAt,listenAt,levelAt;
    int over=-1;
    public Pill(){
        FormBorderStyle=FormBorderStyle.None;
        ShowInTaskbar=false; TopMost=true; DoubleBuffered=true;
        StartPosition=FormStartPosition.Manual;
        BackColor=Color.FromArgb(14,24,44);
        Cursor=Cursors.Hand;
        AccessibleName="EVA01 · Dictar o consultar historial";
        frames.Tick+=Animate;
        Place();
        Microsoft.Win32.SystemEvents.DisplaySettingsChanged+=Reposition;
    }
    protected override bool ShowWithoutActivation {get{return true;}}
    protected override CreateParams CreateParams {
        get {var p=base.CreateParams;p.ExStyle|=0x08080080;return p;}
    }
    protected override void WndProc(ref Message m){
        if(m.Msg==0x21){m.Result=(IntPtr)3;return;}
        base.WndProc(ref m);
    }
    void Reposition(object sender,EventArgs e){if(IsHandleCreated) BeginInvoke((Action)Place);}
    void Place(){
        var area=Screen.PrimaryScreen.WorkingArea;
        int w=(int)Math.Round(now.Width),h=(int)Math.Round(now.Height);
        Bounds=new Rectangle(area.Left+(area.Width-w)/2,area.Bottom-12-h,w,h);
        Render();
    }
    string Activity{get{return shown==null?"":shown.activity??"none";}}
    bool Listening{get{return Activity=="listening";}}
    bool Moves{get{return Activity!="" && Activity!="none";}}
    bool HasChoices{get{return shown!=null && shown.choices!=null && shown.choices.Count>0;}}

    // What EVA is doing, or null for nothing.
    public void Content(Island.Order order){
        bool wasListening=Listening;
        shown=order;over=-1;
        contentAt=clock.ElapsedMilliseconds;
        if(Listening && !wasListening){
            listenAt=contentAt;microphone.Open();
            Array.Clear(bars,0,bars.Length);Array.Clear(target,0,target.Length);
        }
        string name=order==null?null:order.app;
        if(name!=pictureName){
            if(picture!=null)picture.Dispose();
            picture=String.IsNullOrEmpty(name)?null:AppIcon.Load(name,48);
            pictureName=name;
        }
        var next=Wanted();
        if(next!=goal){from=now;goal=next;resizeAt=contentAt;}
        Explain();
        frames.Start();
        Render();
    }
    public void Idle(bool isReady,string text){
        ready=isReady;status=text??"";
        Explain();Render();
    }
    // Straight to the end of every transition (for pictures of each state).
    public void Settle(){
        now=goal;contentAt-=Rest+130;
        for(int i=0;i<bars.Length;i++)bars[i]=0.25f+0.7f*(float)Math.Abs(Math.Sin(i*1.3));
        Place();
    }
    void Explain(){
        string text=shown==null?(ready?status+" · Clic para dictar · Mayús + clic para reacciones · Clic derecho para el historial":status)
            :Listening?"Clic para terminar":HasChoices?"":shown.text;
        hint.SetToolTip(this,text);
    }

    // ---- layout ----

    static readonly StringFormat Lines=new StringFormat(StringFormat.GenericTypographic){Trimming=StringTrimming.EllipsisWord};
    const float Pad=16,IconSide=24,Gap=10,MaxText=380;
    bool HasMark{get{return Moves || picture!=null || (shown!=null && shown.icon!=null && Glyphs.ContainsKey(shown.icon));}}
    string Head{get{var t=shown.text??"";int cut=t.IndexOf('\n');return cut<0?t:t.Substring(0,cut);}}
    string Tail{get{var t=shown.text??"";int cut=t.IndexOf('\n');return cut<0?"":t.Substring(cut+1);}}
    SizeF Measure(string text,Font font){
        if(text.Length==0)return SizeF.Empty;
        using(var g=Graphics.FromHwnd(IntPtr.Zero)){
            var size=g.MeasureString(text,font,new SizeF(MaxText,54),Lines);
            return new SizeF((float)Math.Ceiling(size.Width)+2,(float)Math.Ceiling(size.Height));
        }
    }
    SizeF Wanted(){
        if(shown==null)return new SizeF(46,16);
        if(Listening)return new SizeF(202+(String.IsNullOrEmpty(shown.text)?0:Measure(Head,bold).Width+Gap),40);
        SizeF head=Measure(Head,bold),tail=Measure(Tail,plain);
        float text=Math.Max(head.Width,tail.Width),mark=HasMark?IconSide+(text>0?Gap:0):0;
        float width=Pad*2+mark+text,height=Math.Max(40,20+head.Height+tail.Height);
        if(HasChoices){
            float buttons=-8;
            foreach(var option in shown.choices)buttons+=ButtonWidth(option)+8;
            width=Math.Max(width,Pad*2+buttons);height+=38;
        }
        return new SizeF(Math.Max(width,56),height);
    }
    float ButtonWidth(Island.Option option){
        float keys=String.IsNullOrEmpty(option.shortcut)?0:Measure(option.shortcut,plain).Width+8;
        return Measure(option.label??"",bold).Width+keys+28;
    }
    RectangleF ButtonAt(int index){
        float x=goal.Width-Pad;
        for(int i=shown.choices.Count-1;i>=0;i--){
            float w=ButtonWidth(shown.choices[i]);x-=w;
            if(i==index)return new RectangleF(x,goal.Height-42,w,29);
            x-=8;
        }
        return RectangleF.Empty;
    }
    int Hit(Point p){
        if(HasChoices)for(int i=0;i<shown.choices.Count;i++)if(ButtonAt(i).Contains(p))return i;
        return -1;
    }

    // ---- the mouse ----

    protected override void OnMouseEnter(EventArgs e){hover=true;Render();}
    protected override void OnMouseLeave(EventArgs e){hover=false;over=-1;Render();}
    protected override void OnMouseMove(MouseEventArgs e){
        int next=Hit(e.Location);
        if(next!=over){over=next;Render();}
    }
    protected override void OnMouseUp(MouseEventArgs e){
        if(!ClientRectangle.Contains(e.Location))return;
        if(HasChoices){
            int index=Hit(e.Location);
            if(index>=0 && e.Button==MouseButtons.Left)Choose(index);
            return;
        }
        if(shown==null && (e.Button==MouseButtons.Middle || (e.Button==MouseButtons.Left && (ModifierKeys&Keys.Shift)!=0))){Reactions();return;}
        if(e.Button==MouseButtons.Right){History();return;}
        if(e.Button==MouseButtons.Left)Toggle();
    }
    protected override void OnShown(EventArgs e){base.OnShown(e);Render();}

    // ---- drawing ----

    void Animate(object sender,EventArgs e){
        long at=clock.ElapsedMilliseconds;
        double t=Math.Min(1,(at-resizeAt)/210.0);
        float k=(float)(t*t*(3-2*t));
        var next=new SizeF(from.Width+(goal.Width-from.Width)*k,from.Height+(goal.Height-from.Height)*k);
        if(Listening){
            if(at-levelAt>=60){
                levelAt=at;
                Array.Copy(target,1,target,0,target.Length-1);
                // A voice at arm's length peaks near 0.1: the root lifts it.
                target[target.Length-1]=Math.Min(1,(float)Math.Sqrt(microphone.Level())*1.6f);
            }
            for(int i=0;i<bars.Length;i++)bars[i]+=(target[i]-bars[i])*0.33f;
        }
        if(next!=now){now=next;Place();}
        else if(Moves || at-contentAt<Rest)Render();
        else frames.Stop();
    }
    void Render(){
        if(!IsHandleCreated || !Visible || IsDisposed)return;
        using(var pixels=DrawFrame())Glass.Present(this,pixels);
    }
    static Color Tint(string tone,bool top){
        switch(tone){
            case "ok": return top?Color.FromArgb(38,140,92):Color.FromArgb(10,58,38);
            case "error": return top?Color.FromArgb(176,62,70):Color.FromArgb(78,18,28);
            case "ask": return top?Color.FromArgb(58,112,206):Color.FromArgb(16,42,104);
            case "command": return top?Color.FromArgb(112,92,206):Color.FromArgb(40,28,98);
            default: return top?Color.FromArgb(75,106,144):Color.FromArgb(14,24,47);
        }
    }
    internal Bitmap DrawFrame(){
        int width=Math.Max(1,(int)Math.Round(now.Width)),height=Math.Max(1,(int)Math.Round(now.Height));
        var pixels=new Bitmap(width,height,PixelFormat.Format32bppPArgb);
        using(var g=Graphics.FromImage(pixels)){
            g.SmoothingMode=SmoothingMode.AntiAlias;
            g.InterpolationMode=InterpolationMode.HighQualityBicubic;
            g.TextRenderingHint=System.Drawing.Text.TextRenderingHint.AntiAliasGridFit;
            var all=new Rectangle(0,0,width,height);
            float open=Math.Max(0,Math.Min(1,(now.Height-16)/24f));
            if(open>0){
                int alpha=(int)(open*255);
                string tone=shown==null?"neutral":shown.tone;
                var inset=new RectangleF(0.7f,0.7f,width-1.4f,height-1.4f);
                using(var shell=Glass.Round(inset,Math.Min(20,inset.Height/2)))
                using(var tint=new LinearGradientBrush(all,Color.FromArgb(alpha*82/100,Tint(tone,true)),Color.FromArgb(alpha*90/100,Tint(tone,false)),90f))
                using(var shine=new LinearGradientBrush(all,Color.FromArgb(alpha*85/100,236,251,255),Color.FromArgb(alpha/4,184,219,255),90f))
                using(var rim=new Pen(shine,1.2f)){
                    g.FillPath(tint,shell);
                    g.DrawPath(rim,shell);
                }
            }
            if(shown==null)Wave(g,width,height,open);
            else if(now.Width>goal.Width*0.8f){
                if(Listening)Voice(g,height);
                else Message(g,height);
            }
        }
        return pixels;
    }
    void Wave(Graphics g,float width,float height,float open){
        float cy=height/2f;
        using(var wave=new LinearGradientBrush(new PointF(width/2-20,0),new PointF(width/2+20,0),
             hover?Color.FromArgb(35,152,255):Color.FromArgb(28,105,251),Color.FromArgb(45,202,255)))
        using(var pen=new Pen(wave,hover?2.65f:2.25f){StartCap=LineCap.Round,EndCap=LineCap.Round})
        using(var halo=new Pen(Color.FromArgb(hover?72:48,0,67,171),4.4f){StartCap=LineCap.Round,EndCap=LineCap.Round}){
            for(int i=-5;i<=5;i++){
                float x=width/2f+i*(3.35f+open*3);
                float h=ready?(float)(0.4+4.5*Math.Exp(-i*i/10.0)*Math.Abs(Math.Cos(1.24*i))):0.55f;
                g.DrawLine(halo,x,cy-h,x,cy+h);
                g.DrawLine(pen,x,cy-h,x,cy+h);
            }
        }
    }
    void Voice(Graphics g,float height){
        float cy=height/2f,x=44;
        bool command=shown.tone=="command";
        using(var red=new LinearGradientBrush(new Rectangle(8,(int)cy-13,26,26),Color.FromArgb(255,155,145),Color.FromArgb(250,62,94),75f))
            g.FillEllipse(red,9,cy-12,24,24);
        g.FillRectangle(Brushes.White,17,cy-4,8,8);
        if(!String.IsNullOrEmpty(shown.text)){
            Write(g,Head,bold,Color.White,x,cy);
            x+=Measure(Head,bold).Width+Gap;
        }
        using(var wave=new LinearGradientBrush(new PointF(x-2,0),new PointF(x+80,0),
            command?Color.FromArgb(198,186,255):Color.FromArgb(120,204,255),command?Color.FromArgb(236,230,255):Color.FromArgb(182,249,255)))
        using(var pen=new Pen(wave,2.5f){StartCap=LineCap.Round,EndCap=LineCap.Round})
            for(int i=0;i<bars.Length;i++){
                float h=1+bars[i]*10;
                g.DrawLine(pen,x+i*5.6f,cy-h,x+i*5.6f,cy+h);
            }
        using(var timer=Glass.Round(new RectangleF(goal.Width-66,cy-13,59,26),13))
        using(var shade=new SolidBrush(Color.FromArgb(185,10,21,41)))
        using(var center=new StringFormat{Alignment=StringAlignment.Center,LineAlignment=StringAlignment.Center}){
            g.FillPath(shade,timer);
            g.DrawString(TimeSpan.FromMilliseconds(clock.ElapsedMilliseconds-listenAt).ToString(@"mm\:ss"),bold,Brushes.White,timer.GetBounds(),center);
        }
    }
    void Message(Graphics g,float height){
        float body=height-(HasChoices?38:0),x=Pad;
        if(HasMark){
            Mark(g,new RectangleF(x,body/2-IconSide/2,IconSide,IconSide));
            x+=IconSide+Gap;
        }
        SizeF head=Measure(Head,bold),tail=Measure(Tail,plain);
        float y=(body-head.Height-tail.Height)/2;
        using(var ink=new SolidBrush(Color.White))g.DrawString(Head,bold,ink,new RectangleF(x,y,head.Width+2,head.Height+2),Lines);
        if(tail.Height>0)using(var soft=new SolidBrush(Color.FromArgb(214,228,246)))
            g.DrawString(Tail,plain,soft,new RectangleF(x,y+head.Height,tail.Width+2,tail.Height+2),Lines);
        if(!HasChoices)return;
        for(int i=0;i<shown.choices.Count;i++){
            var option=shown.choices[i];var box=ButtonAt(i);
            float cy=box.Top+box.Height/2;
            Color fill=option.primary?Color.FromArgb(over==i?255:236,255,255,255):Color.FromArgb(over==i?92:52,255,255,255);
            Color ink=option.primary?Color.FromArgb(20,40,84):Color.White;
            using(var shape=Glass.Round(box,box.Height/2))using(var paint=new SolidBrush(fill))g.FillPath(paint,shape);
            Write(g,option.label??"",bold,ink,box.Left+14,cy);
            if(!String.IsNullOrEmpty(option.shortcut))
                Write(g,option.shortcut,plain,Color.FromArgb(178,ink),box.Left+14+Measure(option.label??"",bold).Width+8,cy);
        }
    }
    static void Write(Graphics g,string text,Font font,Color color,float x,float middle){
        using(var ink=new SolidBrush(color)){
            var size=g.MeasureString(text,font,PointF.Empty,Lines);
            g.DrawString(text,font,ink,x,middle-size.Height/2,Lines);
        }
    }
    // The picture beside the words: the app's icon, a symbol, or the movement
    // that says it is still working.
    void Mark(Graphics g,RectangleF box){
        double t=(clock.ElapsedMilliseconds-contentAt)/1000.0;
        float cx=box.Left+box.Width/2,cy=box.Top+box.Height/2;
        Color accent=shown.tone=="command"?Color.FromArgb(222,214,255):Color.White;
        if(Activity=="sending"){
            // Holds while the words wait, then rises and fades away.
            double tail=Math.Max(0,Math.Min(1,(t-shown.ms/1000.0-0.04)/0.16));
            Glyph(g,"arrow.up",Color.FromArgb((int)(255*(1-tail)),accent),cx,cy-(float)(tail*9));
            return;
        }
        if(picture!=null){g.DrawImage(picture,box);return;}
        if(shown.icon!=null && Glyphs.ContainsKey(shown.icon)){Glyph(g,shown.icon,accent,cx,cy);return;}
        if(Activity=="thinking"){
            for(int i=0;i<3;i++){
                float up=(float)Math.Max(0,Math.Sin(t*5.2-i*0.75))*4.5f;
                using(var dot=new SolidBrush(Color.FromArgb(150+(int)(up*23),accent)))g.FillEllipse(dot,cx-10.5f+i*8,cy-2.5f-up,5,5);
            }
            return;
        }
        for(int i=0;i<8;i++){
            double angle=i*Math.PI/4,age=((t*1.3-i/8.0)%1+1)%1;
            using(var dot=new SolidBrush(Color.FromArgb((int)(60+195*(1-age)),accent)))
                g.FillEllipse(dot,cx+(float)Math.Cos(angle)*8-1.8f,cy+(float)Math.Sin(angle)*8-1.8f,3.6f,3.6f);
        }
    }
    void Glyph(Graphics g,string name,Color color,float cx,float cy){
        using(var ink=new SolidBrush(color))
        using(var center=new StringFormat(StringFormat.GenericTypographic){Alignment=StringAlignment.Center,LineAlignment=StringAlignment.Center})
            g.DrawString(Glyphs[name],symbols,ink,new RectangleF(cx-16,cy-15,32,32),center);
    }
    protected override void Dispose(bool disposing){
        if(disposing){
            Microsoft.Win32.SystemEvents.DisplaySettingsChanged-=Reposition;
            frames.Dispose();hint.Dispose();bold.Dispose();plain.Dispose();symbols.Dispose();
            if(picture!=null)picture.Dispose();
        }
        base.Dispose(disposing);
    }
}
