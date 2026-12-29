using System;
using System.Diagnostics;
using System.Drawing.Imaging;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;

sealed class Pill : Form {
    public Action Toggle,History,Reactions;
    readonly float[] bars=new float[13], target=new float[13];
    readonly ToolTip hint=new ToolTip();
    readonly Timer frames=new Timer{Interval=16};
    readonly Stopwatch clock=Stopwatch.StartNew();
    bool listening,idle,hover;
    string label="Cargando…";
    int millis;
    float size,from;
    long start,levelAt;
    public Pill(){
        FormBorderStyle=FormBorderStyle.None;
        ShowInTaskbar=false; TopMost=true; DoubleBuffered=true;
        StartPosition=FormStartPosition.Manual;
        Font=new Font("Segoe UI",9f,FontStyle.Bold);
        BackColor=Color.FromArgb(14,24,44);
        Cursor=Cursors.Hand;
        AccessibleName="EVA01 · Dictar o consultar historial";
        frames.Tick+=Animate;
        ResizePill();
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
    void Reposition(object sender,EventArgs e){if(IsHandleCreated) BeginInvoke((Action)ResizePill);}
    void ResizePill(){
        var area=Screen.PrimaryScreen.WorkingArea;
        int w=46+(int)Math.Round(156*size),h=16+(int)Math.Round(24*size);
        Bounds=new Rectangle(area.Left+(area.Width-w)/2,area.Bottom-12-h,w,h);
        Render();
    }
    void Animate(object sender,EventArgs e){
        long now=clock.ElapsedMilliseconds;
        double t=Math.Min(1,(now-start)/210.0);
        float next=from+((listening?1f:0f)-from)*(float)(t*t*(3-2*t));
        bool resized=next!=size;if(resized){size=next;ResizePill();}
        if(listening){
            for(int i=0;i<bars.Length;i++){
                float goal=now-levelAt>350?0:target[i];
                bars[i]+=(goal-bars[i])*0.33f;
            }
            if(!resized)Render();
        }else if(t>=1)frames.Stop();
    }
    public void State(bool active,bool ready,string title){
        bool change=active!=listening;
        listening=active;idle=ready;label=title;
        if(!active){Array.Clear(target,0,target.Length);millis=0;}
        hint.SetToolTip(this,active?"Clic para terminar · Esc para cancelar":ready?title+" · Mayús + clic para reacciones · Clic derecho para historial":title);
        if(change){
            from=size;start=clock.ElapsedMilliseconds;
            Array.Clear(bars,0,bars.Length);
            frames.Start();
        }
        Render();
    }
    public void Level(int value,int duration){
        Array.Copy(target,1,target,0,target.Length-1);
        target[target.Length-1]=Math.Min(1,value/85f);
        millis=duration;levelAt=clock.ElapsedMilliseconds;
    }
    protected override void OnMouseEnter(EventArgs e){hover=true;Render();}
    protected override void OnMouseLeave(EventArgs e){hover=false;Render();}
    protected override void OnMouseUp(MouseEventArgs e){
        if(!ClientRectangle.Contains(e.Location))return;
        if(!listening && (e.Button==MouseButtons.Middle || (e.Button==MouseButtons.Left && (ModifierKeys&Keys.Shift)!=0))){Reactions();return;}
        if(e.Button==MouseButtons.Right){History();return;}
        if(e.Button==MouseButtons.Left)Toggle();
    }
    protected override void OnShown(EventArgs e){base.OnShown(e);Render();}
    void Render(){
        if(!IsHandleCreated || !Visible || IsDisposed)return;
        using(var pixels=DrawFrame())Glass.Present(this,pixels);
    }
    internal Bitmap DrawFrame(){
        var pixels=new Bitmap(Width,Height,PixelFormat.Format32bppPArgb);
        using(var g=Graphics.FromImage(pixels)){
            g.SmoothingMode=SmoothingMode.AntiAlias;
            g.TextRenderingHint=System.Drawing.Text.TextRenderingHint.AntiAliasGridFit;
            float cy=Height/2f;
            if(size>0){
                int alpha=(int)(size*255);
                var inset=new RectangleF(0.7f,0.7f,Width-1.4f,Height-1.4f);
                using(var shell=Glass.Round(inset,inset.Height/2))
                using(var tint=new LinearGradientBrush(ClientRectangle,
                    Color.FromArgb(alpha*69/100,75,106,144),Color.FromArgb(alpha*80/100,14,24,47),90f))
                using(var shine=new LinearGradientBrush(ClientRectangle,
                    Color.FromArgb(alpha*85/100,236,251,255),Color.FromArgb(alpha/4,184,219,255),90f))
                using(var rim=new Pen(shine,1.2f)){
                    g.FillPath(tint,shell);
                    g.DrawPath(rim,shell);
                }
            }
            if(size<0.87f){
                using(var wave=new LinearGradientBrush(new Point(6,0),new Point(Width-6,0),
                     hover?Color.FromArgb(35,152,255):Color.FromArgb(28,105,251),Color.FromArgb(45,202,255)))
                using(var pen=new Pen(wave,hover?2.65f:2.25f){StartCap=LineCap.Round,EndCap=LineCap.Round})
                using(var halo=new Pen(Color.FromArgb(hover?72:48,0,67,171),4.4f){StartCap=LineCap.Round,EndCap=LineCap.Round}){
                    for(int i=-5;i<=5;i++){
                        float x=Width/2f+i*(3.35f+size*3);
                        float h=idle||listening?(float)(0.4+4.5*Math.Exp(-i*i/10.0)*Math.Abs(Math.Cos(1.24*i))):0.55f;
                        g.DrawLine(halo,x,cy-h,x,cy+h);
                        g.DrawLine(pen,x,cy-h,x,cy+h);
                    }
                }
            }else{
                using(var red=new LinearGradientBrush(new Rectangle(10,7,25,25),Color.FromArgb(255,155,145),Color.FromArgb(250,62,94),75f))
                using(var wave=new LinearGradientBrush(new Point(43,0),new Point(124,0),Color.FromArgb(120,204,255),Color.FromArgb(182,249,255)))
                using(var pen=new Pen(wave,2.5f){StartCap=LineCap.Round,EndCap=LineCap.Round})
                using(var timer=Glass.Round(new RectangleF(Width-66,cy-13,59,26),13))
                using(var shade=new SolidBrush(Color.FromArgb(185,10,21,41)))
                using(var format=new StringFormat{Alignment=StringAlignment.Center,LineAlignment=StringAlignment.Center}){
                    g.FillEllipse(red,9,cy-12,24,24);
                    g.FillRectangle(Brushes.White,17,cy-4,8,8);
                    for(int i=0;i<bars.Length;i++){
                        float h=1+bars[i]*10;
                        g.DrawLine(pen,44+i*5.6f,cy-h,44+i*5.6f,cy+h);
                    }
                    g.FillPath(shade,timer);
                    g.DrawString(TimeSpan.FromMilliseconds(millis).ToString(@"mm\:ss"),Font,Brushes.White,timer.GetBounds(),format);
                }
            }
        }
        return pixels;
    }
    protected override void Dispose(bool disposing){
        if(disposing){Microsoft.Win32.SystemEvents.DisplaySettingsChanged-=Reposition;frames.Dispose();hint.Dispose();}
        base.Dispose(disposing);
    }
}
