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
