using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Windows.Forms;

static class Brand {
    static Stream Asset(string name){
        return typeof(Brand).Assembly.GetManifestResourceStream(name);
    }
    static Icon Load(string file,int size){
        using(var stream=Asset(file))
        using(var icon=new Icon(stream,size,size))return (Icon)icon.Clone();
    }
    public static readonly Icon App=Load("EVA01.ico",48),Ready=Load("EVA01.ico",20),
        Recording=Load("Recording.ico",20),Busy=Load("Busy.ico",20);
    public static readonly Bitmap Tiles=ReadTiles();
    static Bitmap ReadTiles(){
        using(var stream=Asset("Reactions.png"))
        using(var img=Image.FromStream(stream))return new Bitmap(img);
    }
    public static Rectangle Source(int i){return new Rectangle(i%6*128,i/6*128,128,128);}
    public static Bitmap Tile(int i){return Tiles.Clone(Source(i),PixelFormat.Format32bppArgb);}
    public static void CopyImage(int i){
        using(var tile=Tile(i))
        using(var stream=new MemoryStream()){
            tile.Save(stream,ImageFormat.Png);
            stream.Position=0;
            var data=new DataObject();
            data.SetData("PNG",false,stream);
            data.SetImage(tile);
            Clipboard.SetDataObject(data,true);
        }
    }
}

sealed class ReactionPicker:Form {
    internal static readonly string[] Symbols={"✓","♥","✦","⚡","∞","↗","★","◇","☀","☾","♫","✕"};
    static readonly string[] Labels={"Listo","Amor","Brillo","Energía","Infinito","Avance","Estrella","Diamante","Sol","Luna","Música","No"};
    // It leaves by itself: soon after the mouse does, later if it never came.
    const int Untouched=12000,Abandoned=1500;
    readonly Timer expiration=new Timer();
    readonly Font small=new Font("Segoe UI",9);
    int hover=-1;
    bool insert;
    public Action<int,bool> Pick;
    public ReactionPicker(){
        ShowInTaskbar=false;TopMost=true;DoubleBuffered=true;
        FormBorderStyle=FormBorderStyle.None;StartPosition=FormStartPosition.Manual;
        AutoScaleMode=AutoScaleMode.None;ClientSize=new Size(372,164);
        AccessibleName="EVA01 · Reacciones rápidas";
        expiration.Tick+=delegate{Dismiss();};
    }
    public void Open(Rectangle anchor,bool direct){
        insert=direct;hover=-1;
        var area=Screen.FromRectangle(anchor).WorkingArea;
        Location=new Point(Math.Max(area.Left,Math.Min(area.Right-Width,anchor.Left+anchor.Width/2-Width/2)),Math.Max(area.Top,anchor.Top-Height-12));
        Show();Render();expiration.Interval=Untouched;expiration.Start();
    }
    public void Dismiss(){expiration.Stop();Hide();Pick=null;}
    protected override bool ShowWithoutActivation{get{return true;}}
    protected override CreateParams CreateParams{get{var p=base.CreateParams;p.ExStyle|=0x08080080;return p;}}
    protected override void WndProc(ref Message m){
        if(m.Msg==0x21){m.Result=(IntPtr)3;return;}
        base.WndProc(ref m);
    }
    static Rectangle Cell(int i){return new Rectangle(13+i%6*58,12+i/6*58,56,56);}
    int Hit(Point p){
        for(int i=0;i<12;i++)if(Cell(i).Contains(p))return i;
        return -1;
    }
    protected override void OnMouseMove(MouseEventArgs e){
        int next=Hit(e.Location);
        if(next!=hover){hover=next;Cursor=next<0?Cursors.Default:Cursors.Hand;Render();}
        expiration.Stop();
    }
    protected override void OnMouseLeave(EventArgs e){hover=-1;Render();expiration.Interval=Abandoned;expiration.Start();}
    protected override void OnMouseUp(MouseEventArgs e){
        int i=Hit(e.Location);
        if(i<0)return;
        var callback=Pick;
        Dismiss();
        if(callback!=null)callback(i,e.Button==MouseButtons.Right);
    }
    void Render(){
        if(!IsHandleCreated || !Visible)return;
        using(var pixels=DrawFrame())Glass.Present(this,pixels);
    }
    internal Bitmap DrawFrame(){
        var pixels=new Bitmap(Width,Height,PixelFormat.Format32bppPArgb);
        using(var g=Graphics.FromImage(pixels)){
            g.SmoothingMode=SmoothingMode.AntiAlias;
            g.InterpolationMode=InterpolationMode.HighQualityBicubic;
            g.TextRenderingHint=System.Drawing.Text.TextRenderingHint.AntiAliasGridFit;
            Glass.Pane(g,new Rectangle(0,0,Width,Height),24,210,Color.FromArgb(58,64,76),Color.FromArgb(26,30,38));
            for(int i=0;i<12;i++){
                var r=Cell(i);
                if(hover==i)using(var shape=Glass.Round(r,14))using(var tint=new SolidBrush(Color.FromArgb(44,255,255,255)))g.FillPath(tint,shape);
                g.DrawImage(Brand.Tiles,new Rectangle(r.X+8,r.Y+8,40,40),Brand.Source(i),GraphicsUnit.Pixel);
            }
            string says=hover<0?"Clic derecho para copiar la imagen":Labels[hover]+" · "+(insert?"insertar":"copiar");
            using(var ink=new SolidBrush(Color.FromArgb(hover<0?150:235,Color.White)))
            using(var center=new StringFormat{Alignment=StringAlignment.Center,LineAlignment=StringAlignment.Center})
                g.DrawString(says,small,ink,new RectangleF(0,130,Width,26),center);
        }
        return pixels;
    }
    protected override void Dispose(bool disposing){
        if(disposing){expiration.Dispose();small.Dispose();}
        base.Dispose(disposing);
    }
}
