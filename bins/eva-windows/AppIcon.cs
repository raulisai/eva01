using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;

// An app's own icon, from the shell name EVA01 opens it with.
static class AppIcon {
    [ComImport,Guid("BCC18B79-BA16-442F-80C4-8A59C30C463B"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IImages{
        [PreserveSig] int GetImage(Size size,int flags,out IntPtr bitmap);
    }
    [DllImport("shell32.dll",CharSet=CharSet.Unicode)]
    static extern int SHCreateItemFromParsingName(string name,IntPtr context,ref Guid id,[MarshalAs(UnmanagedType.Interface)] out IImages item);
    [StructLayout(LayoutKind.Sequential)] struct Section{
        public int type,width,height,stride;public short planes,depth;public IntPtr bits;
        public int headerSize,headerWidth,headerHeight;public short headerPlanes,headerDepth;
        public int compression,imageSize,xPels,yPels,used,important,red,green,blue;public IntPtr handle;public int offset;
    }
    [DllImport("gdi32.dll")] static extern int GetObject(IntPtr bitmap,int size,out Section section);
    [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr bitmap);
    public static Bitmap Load(string name,int side){
        IImages item;var id=typeof(IImages).GUID;IntPtr handle;
        if(SHCreateItemFromParsingName(name,IntPtr.Zero,ref id,out item)!=0 || item.GetImage(new Size(side,side),4,out handle)!=0)return null;
        try{
            Section s;
            if(GetObject(handle,Marshal.SizeOf(typeof(Section)),out s)==0 || s.bits==IntPtr.Zero || s.depth!=32)return null;
            using(var view=new Bitmap(s.width,s.height,s.stride,PixelFormat.Format32bppPArgb,s.bits)){
                var copy=new Bitmap(view);
                if(s.headerHeight>0)copy.RotateFlip(RotateFlipType.RotateNoneFlipY);
                return copy;
            }
        }finally{DeleteObject(handle);}
    }
}
