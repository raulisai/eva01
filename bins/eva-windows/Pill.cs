using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Windows.Forms;

// The pill: a small wave while nothing happens, and what EVA is doing the rest
// of the time — the voice waves, a message, a question with its buttons. It says as
// little as it can: while dictating there are only the waves, and the options
// come off its sides like two drops when the mouse is over it.
sealed class Pill : Form {
    public Action Toggle,Cancel,History,Reactions;
    public Action<int> Choose;
    const int Rest=250;
    static readonly Dictionary<string,string> Glyphs=new Dictionary<string,string>{
        {"arrow.up","\uE74A"},{"bolt.fill","\uE945"},{"bubble.left","\uE8BD"},{"doc.on.clipboard","\uE8C8"},{"globe","\uE774"},
        {"hand.wave","\uE76E"},{"magnifyingglass","\uE721"},{"mic","\uE720"},{"pencil","\uE70F"},{"sparkles","\uE735"},
        {"text.cursor","\uE8AC"},{"waveform","\uE9D9"}};
    // How loud the voice was, from now (0, the middle) back in time (the ends).
    readonly float[] bars=new float[7], target=new float[7];
    readonly ToolTip hint=new ToolTip();
    readonly Timer frames=new Timer{Interval=16};
    readonly Stopwatch clock=Stopwatch.StartNew();
    readonly Font bold=new Font("Segoe UI Semibold",9f), plain=new Font("Segoe UI",9f), symbols=new Font("Segoe MDL2 Assets",13f);
    readonly Microphone microphone=new Microphone();
    Island.Order shown;
    Bitmap picture;
    string pictureName;
    bool ready,hover;
    string status="Iniciando…";
    // Where the size comes from and goes to, and when each thing began.
    SizeF from=new SizeF(46,16),now=new SizeF(46,16),goal=new SizeF(46,16);
    long resizeAt,contentAt,levelAt;
    // How far the drops have come off the sides (0 to 1), and how fast.
    float drops,pull;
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
            microphone.Open();drops=pull=0;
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
        for(int i=0;i<bars.Length;i++)bars[i]=0.25f+0.7f*(float)Math.Abs(Math.Cos(i*1.3));
        Place();
    }
    // The drops at this point of their way out (for pictures).
    public void Spread(float amount){drops=amount;}
    void Explain(){
        string text=shown==null?(ready?status+" · Clic para dictar · Mayús + clic para reacciones · Clic derecho para el historial":status)
            :Listening || HasChoices?"":shown.text;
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
        if(Listening)return new SizeF(196,40);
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
    const int CancelDrop=100,FinishDrop=101;
    const float DropRadius=14,DropGap=9;
    // The part of the pill that holds the waves, while listening.
    RectangleF Body{get{
        float open=Math.Max(0,Math.Min(1,(now.Height-16)/24f)),w=Math.Min(now.Width,46+66*open),h=16+18*open;
        return new RectangleF((now.Width-w)/2,(now.Height-h)/2,w,h);
    }}
    float DropAt(int side){
        var body=Body;
        float tucked=body.Width/2-body.Height/2,free=body.Width/2+DropGap+DropRadius;
        return now.Width/2+side*(tucked+(free-tucked)*drops);
    }
    int Hit(Point p){
        if(Listening && drops>0.5f)foreach(int side in new[]{-1,1}){
            float dx=p.X-DropAt(side),dy=p.Y-now.Height/2;
            if(dx*dx+dy*dy<=DropRadius*DropRadius)return side<0?CancelDrop:FinishDrop;
        }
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
        if(e.Button==MouseButtons.Left && Hit(e.Location)==CancelDrop){Cancel();return;}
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
            if(at-levelAt>=50){
                levelAt=at;
                Array.Copy(target,0,target,1,target.Length-1);
                // A voice at arm's length peaks near 0.1: the root lifts it.
                target[0]=Math.Min(1,(float)Math.Sqrt(microphone.Level())*1.6f);
            }
            // Asked of the mouse itself: between the pill and a drop there is
            // no window under it.
            var mouse=PointToClient(MousePosition);
            bool near=drops>0.05f?new RectangleF(-8,-8,now.Width+16,now.Height+16).Contains(mouse):Body.Contains(mouse);
            pull=(pull+((near?1:0)-drops)*0.13f)*0.7f;
            drops=Math.Max(0,Math.Min(1.06f,drops+pull));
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
    // Smoked glass, barely coloured by what it says.
    static Color Tint(string tone,bool top){
        switch(tone){
            case "ok": return top?Color.FromArgb(44,68,60):Color.FromArgb(20,38,32);
            case "error": return top?Color.FromArgb(86,48,54):Color.FromArgb(50,22,28);
            case "command": return top?Color.FromArgb(62,58,88):Color.FromArgb(32,29,52);
            default: return top?Color.FromArgb(58,64,76):Color.FromArgb(26,30,38);
        }
    }
    // Working, with nothing to say about it.
    bool Quiet{get{return shown!=null && String.IsNullOrEmpty(shown.text) && !HasChoices;}}
    internal Bitmap DrawFrame(){
        int width=Math.Max(1,(int)Math.Round(now.Width)),height=Math.Max(1,(int)Math.Round(now.Height));
        var pixels=new Bitmap(width,height,PixelFormat.Format32bppPArgb);
        using(var g=Graphics.FromImage(pixels)){
            g.SmoothingMode=SmoothingMode.AntiAlias;
            g.InterpolationMode=InterpolationMode.HighQualityBicubic;
            g.TextRenderingHint=System.Drawing.Text.TextRenderingHint.AntiAliasGridFit;
            var all=new Rectangle(0,0,width,height);
            float open=Math.Max(0,Math.Min(1,(now.Height-16)/24f));
            if(Listening)Drops(g,width,height,open);
            else if(open>0){
                int alpha=(int)(open*(shown==null || Quiet?38:210));
                string tone=shown==null?"neutral":shown.tone;
                Glass.Pane(g,all,20,alpha,Tint(tone,true),Tint(tone,false));
            }
            if(shown==null)Wave(g,width,height,open);
            else if(Listening)Voice(g,width,height);
            else if(now.Width>goal.Width*0.8f)Message(g,height);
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
    // The glass under the waves: almost nothing, until the mouse calls the
    // drops out and there is something to press. All of it is drawn solid
    // first and faded as one, so the parts can overlap while they separate.
    void Drops(Graphics g,int width,int height,float open){
        float out01=Math.Max(0,Math.Min(1,drops));
        var body=Body;
        using(var layer=new Bitmap(width,height,PixelFormat.Format32bppPArgb))
        using(var shapes=new GraphicsPath(FillMode.Winding))
        using(var fade=new ImageAttributes()){
            using(var capsule=Glass.Round(RectangleF.Inflate(body,-0.7f,-0.7f),body.Height/2-0.7f))shapes.AddPath(capsule,false);
            if(out01>0.02f)foreach(int side in new[]{-1,1}){
                float x=DropAt(side),cy=height/2f,r=DropRadius*(0.55f+0.45f*out01)-0.7f;
                shapes.AddEllipse(x-r,cy-r,r*2,r*2);
                Neck(shapes,width/2f+side*(body.Width/2-body.Height/2),body.Height/2-0.7f,x,r,cy,out01);
            }
            using(var ink=Graphics.FromImage(layer))
            using(var rim=new Pen(Color.FromArgb(214,226,240),1.4f))
            using(var glass=new LinearGradientBrush(new Rectangle(0,0,width,height),Tint("neutral",true),Tint("neutral",false),90f)){
                ink.SmoothingMode=SmoothingMode.AntiAlias;
                ink.DrawPath(rim,shapes);ink.FillPath(glass,shapes);
            }
            fade.SetColorMatrix(new ColorMatrix{Matrix33=open*(0.11f+0.61f*out01)});
            g.DrawImage(layer,new Rectangle(0,0,width,height),0,0,width,height,GraphicsUnit.Pixel,fade);
        }
        float shows=Math.Max(0,(out01-0.55f)/0.45f);
        if(shows<=0)return;
        float mid=height/2f,left=DropAt(-1),right=DropAt(1);
        using(var pen=new Pen(Color.FromArgb((int)(shows*(over==CancelDrop?255:190)),Color.White),1.7f){StartCap=LineCap.Round,EndCap=LineCap.Round}){
            g.DrawLine(pen,left-3.8f,mid-3.8f,left+3.8f,mid+3.8f);g.DrawLine(pen,left-3.8f,mid+3.8f,left+3.8f,mid-3.8f);
        }
        using(var stop=Glass.Round(new RectangleF(right-4.2f,mid-4.2f,8.4f,8.4f),2.2f))
        using(var paint=new SolidBrush(Color.FromArgb((int)(shows*(over==FinishDrop?255:215)),255,105,97)))g.FillPath(paint,stop);
    }
    // What still joins a drop to the pill: thinner the further it goes, until
    // it lets go.
    static void Neck(GraphicsPath shapes,float ax,float ar,float bx,float br,float cy,float amount){
        float hold=1-amount/0.8f;
        if(hold<=0)return;
        float side=bx<ax?-1:1,a=ax+side*ar*0.72f,b=bx-side*br*0.5f,ay=ar*0.69f,by=br*0.86f;
        if((b-a)*side<=0)return;
        float mid=(a+b)/2,waist=Math.Min(ay,by)*hold;
        using(var neck=new GraphicsPath()){
            neck.AddBezier(a,cy-ay,mid,cy-waist,mid,cy-waist,b,cy-by);
            neck.AddLine(b,cy-by,b,cy+by);
            neck.AddBezier(b,cy+by,mid,cy+waist,mid,cy+waist,a,cy+ay);
            neck.CloseFigure();
            // Both sides must wind the same way as the rest, or they cancel out.
            if(side<0)neck.Reverse();
            shapes.AddPath(neck,false);
        }
    }
    // The same wave as at rest, opened by the voice from the middle outwards.
    void Voice(Graphics g,float width,float height){
        float cy=height/2f,open=Math.Max(0,Math.Min(1,(now.Height-16)/24f)),step=3.35f+2.95f*open;
        bool command=shown.tone=="command";
        using(var wave=new LinearGradientBrush(new PointF(width/2-44,0),new PointF(width/2+44,0),
            command?Color.FromArgb(142,108,255):Color.FromArgb(28,115,255),command?Color.FromArgb(214,140,255):Color.FromArgb(56,210,255)))
        using(var pen=new Pen(wave,2.6f){StartCap=LineCap.Round,EndCap=LineCap.Round})
        using(var halo=new Pen(Color.FromArgb(44,0,30,90),4.6f){StartCap=LineCap.Round,EndCap=LineCap.Round})
            for(int i=1-bars.Length;i<bars.Length;i++){
                int away=Math.Abs(i);
                float x=width/2f+i*step,h=0.8f+bars[away]*(11.5f-away*0.9f);
                g.DrawLine(halo,x,cy-h,x,cy+h);
                g.DrawLine(pen,x,cy-h,x,cy+h);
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
        Color accent=Quiet?(shown.tone=="command"?Color.FromArgb(160,122,255):Color.FromArgb(48,158,255)):shown.tone=="command"?Color.FromArgb(222,214,255):Color.White;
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
