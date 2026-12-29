using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Windows.Forms;

static class Glass {
    internal static readonly Color Ink=Color.FromArgb(245,249,255), Surface=Color.FromArgb(31,43,63),
        Frost=Color.FromArgb(46,61,84), Blue=Color.FromArgb(46,113,231);
    [DllImport("dwmapi.dll")] static extern int DwmSetWindowAttribute(IntPtr h,int attr,ref int value,int length);
    [DllImport("dwmapi.dll")] static extern int DwmExtendFrameIntoClientArea(IntPtr h,ref Margins area);
    [StructLayout(LayoutKind.Sequential)] struct Margins{public int left,right,top,bottom;}
    public static void Style(Form form){
        form.Icon=Brand.App;form.BackColor=Surface;
        form.ForeColor=Ink;
        form.HandleCreated+=delegate{
            if(SystemInformation.HighContrast)return;
            int dark=1,round=2,acrylic=3;
            DwmSetWindowAttribute(form.Handle,20,ref dark,4);
            DwmSetWindowAttribute(form.Handle,33,ref round,4);
            var area=new Margins{left=-1,right=-1,top=-1,bottom=-1};
            if(DwmSetWindowAttribute(form.Handle,38,ref acrylic,4)==0 &&
               DwmExtendFrameIntoClientArea(form.Handle,ref area)==0)form.BackColor=Color.Black;
        };
    }
    public static GraphicsPath Round(RectangleF rect,float radius){
        var path=new GraphicsPath();
        float d=radius*2;
        path.AddArc(rect.Left,rect.Top,d,d,180,90);
        path.AddArc(rect.Right-d,rect.Top,d,d,270,90);
        path.AddArc(rect.Right-d,rect.Bottom-d,d,d,0,90);
        path.AddArc(rect.Left,rect.Bottom-d,d,d,90,90);
        path.CloseFigure();return path;
    }
    public static void Clip(Control c,int radius){
        c.SizeChanged+=delegate{
            if(c.Width<2*radius || c.Height<2*radius)return;
            using(var shape=Round(c.ClientRectangle,radius))c.Region=new Region(shape);
        };
        if(c.Width>=2*radius && c.Height>=2*radius)
            using(var shape=Round(c.ClientRectangle,radius))c.Region=new Region(shape);
    }
    public static void ButtonStyle(Button b){
        b.FlatStyle=FlatStyle.Flat;b.FlatAppearance.BorderSize=0;
        b.UseVisualStyleBackColor=false;b.ForeColor=Ink;b.BackColor=Frost;
        b.FlatAppearance.MouseOverBackColor=Color.FromArgb(62,84,116);
        b.Cursor=Cursors.Hand;
        Clip(b,14);
    }
    // Per-pixel premultiplied alpha keeps the desktop between strokes untouched.
    [StructLayout(LayoutKind.Sequential,Pack=1)]
    struct Blend {public byte op,flags,opacity,alpha;}
    [DllImport("user32.dll",SetLastError=true)]
    static extern bool UpdateLayeredWindow(IntPtr window,IntPtr screen,ref Point dest,ref Size size,IntPtr dc,ref Point src,int key,ref Blend blend,int flags);
    [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr dc);
    [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr dc,IntPtr obj);
    [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr obj);
    [DllImport("gdi32.dll")] static extern bool DeleteDC(IntPtr dc);
    public static void Present(Form form,Bitmap bitmap){
        IntPtr dc=CreateCompatibleDC(IntPtr.Zero);
        IntPtr image=IntPtr.Zero,old=IntPtr.Zero;
        try{
            image=bitmap.GetHbitmap(Color.FromArgb(0));
            old=SelectObject(dc,image);
            Point origin=Point.Empty,dest=form.Location;
            Size size=bitmap.Size;
            var blend=new Blend{opacity=255,alpha=1};
            if(!UpdateLayeredWindow(form.Handle,IntPtr.Zero,ref dest,ref size,dc,ref origin,0,ref blend,2))
                throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        }finally{
            if(old!=IntPtr.Zero)SelectObject(dc,old);
            if(image!=IntPtr.Zero)DeleteObject(image);
            DeleteDC(dc);
        }
    }
}

sealed class GlassMenu : ToolStripProfessionalRenderer {
    public GlassMenu(){RoundedEdges=true;}
    protected override void OnRenderToolStripBackground(ToolStripRenderEventArgs e){
        var bounds=e.ToolStrip.ClientRectangle;
        if(bounds.Width<1 || bounds.Height<1)return;
        using(var brush=new LinearGradientBrush(bounds,Color.FromArgb(52,70,95),Color.FromArgb(21,31,50),75f))
            e.Graphics.FillRectangle(brush,bounds);
    }
    protected override void OnRenderToolStripBorder(ToolStripRenderEventArgs e){
        var b=e.ToolStrip.ClientRectangle;
        using(var p=new Pen(Color.FromArgb(122,153,194)))e.Graphics.DrawRectangle(p,0,0,b.Width-1,b.Height-1);
    }
    protected override void OnRenderImageMargin(ToolStripRenderEventArgs e){}
    protected override void OnRenderMenuItemBackground(ToolStripItemRenderEventArgs e){
        if(!e.Item.Selected || !e.Item.Enabled)return;
        var box=new Rectangle(4,1,e.Item.Width-8,e.Item.Height-2);
        if(box.Height<14 || box.Width<14)return;
        e.Graphics.SmoothingMode=SmoothingMode.AntiAlias;
        using(var path=Glass.Round(box,7))
        using(var fill=new SolidBrush(Glass.Blue))e.Graphics.FillPath(fill,path);
    }
    protected override void OnRenderItemText(ToolStripItemTextRenderEventArgs e){
        e.TextColor=e.Item.Enabled?Glass.Ink:Color.FromArgb(181,210,244);
        base.OnRenderItemText(e);
    }
    protected override void OnRenderArrow(ToolStripArrowRenderEventArgs e){
        e.ArrowColor=Glass.Ink;base.OnRenderArrow(e);
    }
    protected override void OnRenderSeparator(ToolStripSeparatorRenderEventArgs e){
        using(var pen=new Pen(Color.FromArgb(76,96,124)))e.Graphics.DrawLine(pen,10,3,e.Item.Width-10,3);
    }
}
