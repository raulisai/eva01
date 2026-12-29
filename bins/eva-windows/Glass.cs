using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Windows.Forms;

static class Glass {
    public static GraphicsPath Round(RectangleF rect,float radius){
        var path=new GraphicsPath();
        float d=radius*2;
        path.AddArc(rect.Left,rect.Top,d,d,180,90);
        path.AddArc(rect.Right-d,rect.Top,d,d,270,90);
        path.AddArc(rect.Right-d,rect.Bottom-d,d,d,0,90);
        path.AddArc(rect.Left,rect.Bottom-d,d,d,90,90);
        path.CloseFigure();return path;
    }
    // A sheet of glass: see-through, lit from above, with a thin bright edge.
    public static void Pane(Graphics g,Rectangle all,float radius,int alpha,Color top,Color bottom){
        var inset=new RectangleF(all.X+0.7f,all.Y+0.7f,all.Width-1.4f,all.Height-1.4f);
        using(var shell=Round(inset,Math.Min(radius,inset.Height/2)))
        using(var tint=new LinearGradientBrush(all,Color.FromArgb(alpha*88/100,top),Color.FromArgb(alpha,bottom),90f))
        using(var shine=new LinearGradientBrush(all,Color.FromArgb(alpha*60/100,255,255,255),Color.FromArgb(alpha*14/100,255,255,255),90f))
        using(var rim=new Pen(shine,1f)){
            g.FillPath(tint,shell);
            g.DrawPath(rim,shell);
        }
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
