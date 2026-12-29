using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Windows.Automation;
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
    readonly Timer expiration=new Timer{Interval=15000};
    readonly Font title=new Font("Segoe UI",11,FontStyle.Bold);
    readonly Font small=new Font("Segoe UI",9);
    int hover=-1;
    bool insert;
    public Action<int,bool> Pick;
    public ReactionPicker(){
        ShowInTaskbar=false;TopMost=true;DoubleBuffered=true;
        FormBorderStyle=FormBorderStyle.None;StartPosition=FormStartPosition.Manual;
        AutoScaleMode=AutoScaleMode.None;ClientSize=new Size(436,233);
        AccessibleName="EVA01 · Reacciones rápidas";
        BackColor=Glass.Surface;
        Glass.Clip(this,22);
        expiration.Tick+=delegate{Dismiss();};
    }
    public void Open(Rectangle anchor,bool direct){
        insert=direct;hover=-1;
        var area=Screen.FromRectangle(anchor).WorkingArea;
        Location=new Point(Math.Max(area.Left,Math.Min(area.Right-Width,anchor.Left+anchor.Width/2-Width/2)),Math.Max(area.Top,anchor.Top-Height-12));
        Show();Invalidate();expiration.Start();
    }
    public void Dismiss(){expiration.Stop();Hide();Pick=null;}
    protected override bool ShowWithoutActivation{get{return true;}}
    protected override CreateParams CreateParams{get{var p=base.CreateParams;p.ExStyle|=0x08000080;return p;}}
    protected override void WndProc(ref Message m){
        if(m.Msg==0x21){m.Result=(IntPtr)3;return;}
        base.WndProc(ref m);
    }
    static Rectangle Cell(int i){return new Rectangle(13+i%6*69,42+i/6*75,65,73);}
    int Hit(Point p){
        if(p.Y<41 && p.X>Width-46)return 12;
        for(int i=0;i<12;i++)if(Cell(i).Contains(p))return i;
        return -1;
    }
    protected override void OnMouseMove(MouseEventArgs e){
        int next=Hit(e.Location);
        if(next!=hover){hover=next;Cursor=next<0?Cursors.Default:Cursors.Hand;Invalidate();}
        expiration.Stop();expiration.Start();
    }
    protected override void OnMouseLeave(EventArgs e){hover=-1;Invalidate();}
    protected override void OnMouseUp(MouseEventArgs e){
        int i=Hit(e.Location);
        if(i<0)return;
        var callback=Pick;
        Dismiss();
        if(i<12 && callback!=null)callback(i,e.Button==MouseButtons.Right);
    }
    protected override void OnPaint(PaintEventArgs e){
        var g=e.Graphics;
        g.SmoothingMode=SmoothingMode.AntiAlias;
        g.InterpolationMode=InterpolationMode.HighQualityBicubic;
        using(var backdrop=new LinearGradientBrush(ClientRectangle,Color.FromArgb(49,68,99),Color.FromArgb(13,23,42),70f))
            g.FillRectangle(backdrop,ClientRectangle);
        using(var edge=Glass.Round(new RectangleF(1,1,Width-2,Height-2),21))
        using(var rim=new Pen(Color.FromArgb(105,202,224,255)))g.DrawPath(rim,edge);
        TextRenderer.DrawText(g,"Reacciones rápidas",title,new Point(18,11),Glass.Ink);
        TextRenderer.DrawText(g,"×",title,new Point(Width-34,10),hover==12?Color.White:Color.LightSteelBlue);
        for(int i=0;i<12;i++){
            Rectangle r=Cell(i);
            if(hover==i)using(var shape=Glass.Round(r,13))using(var tint=new SolidBrush(Color.FromArgb(48,255,255,255)))g.FillPath(tint,shape);
            g.DrawImage(Brand.Tiles,new Rectangle(r.X+10,r.Y+4,45,45),Brand.Source(i),GraphicsUnit.Pixel);
            TextRenderer.DrawText(g,Labels[i],small,new Rectangle(r.X,r.Y+49,r.Width,22),Glass.Ink,TextFormatFlags.HorizontalCenter|TextFormatFlags.VerticalCenter);
        }
        TextRenderer.DrawText(g,(insert?"Clic para insertar":"Clic para copiar")+" el símbolo   ·   Clic derecho para copiar la imagen",small,
            new Rectangle(4,193,Width-8,32),Color.FromArgb(193,216,244),TextFormatFlags.HorizontalCenter|TextFormatFlags.VerticalCenter);
    }
    protected override void Dispose(bool disposing){
        if(disposing){expiration.Dispose();small.Dispose();title.Dispose();}
        base.Dispose(disposing);
    }
}

sealed partial class Tray {
    readonly ReactionPicker reactions=new ReactionPicker();
    void ShowReactions(bool direct){
        if(reactions.Visible){reactions.Dismiss();return;}
        if(holding||editing)return;
        IntPtr window=GetForegroundWindow();
        AutomationElement original=null;
        if(direct){
            try{original=SafeField();}
            catch(Exception ex){Alert(ex.Message);return;}
        }
        reactions.Pick=delegate(int index,bool image){
            try{
                if(image){Brand.CopyImage(index);tray.ShowBalloonTip(1800,"EVA01","Imagen copiada · Ctrl + V para pegar",ToolTipIcon.Info);return;}
                string text=ReactionPicker.Symbols[index];
                if(!direct){CopyText(text);return;}
                if(window==IntPtr.Zero || GetForegroundWindow()!=window || !Automation.Compare(original,SafeField()))
                    throw new InvalidOperationException("Cambió el campo de texto. Vuelve a elegir la reacción.");
                if(GetAsyncKeyState(17)<0||GetAsyncKeyState(18)<0||GetAsyncKeyState(91)<0||GetAsyncKeyState(92)<0)
                    throw new InvalidOperationException("Suelta las teclas modificadoras antes de insertar.");
                Inject(text,0);
            }catch(Exception ex){Alert(ex.Message);}
        };
        reactions.Open(pill.Bounds,direct);
    }
}
