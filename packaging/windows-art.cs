// Build-time vector artwork. All dimensions below are in a 128-unit square.
using System;
using System.IO;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Collections.Generic;

class Artwork {
    static Color C(string hex){return ColorTranslator.FromHtml("#"+hex);}
    static GraphicsPath Tile(){
        var p=new GraphicsPath();
        p.AddArc(3,3,58,58,180,90);p.AddArc(67,3,58,58,270,90);
        p.AddArc(67,67,58,58,0,90);p.AddArc(3,67,58,58,90,90);p.CloseFigure();return p;
    }
    static void Star(Graphics g,Brush b,float x,float y,float r,int n,float inner){
        var points=new PointF[2*n];
        for(int i=0;i<points.Length;i++){
            double a=i*Math.PI/n-Math.PI/2;
            float s=i%2==0?r:r*inner;
            points[i]=new PointF(x+(float)Math.Cos(a)*s,y+(float)Math.Sin(a)*s);
        }
        g.FillPolygon(b,points);
    }
    static void Symbol(Graphics g,int index,Brush b){
        using(var pen=new Pen(b,10){StartCap=LineCap.Round,EndCap=LineCap.Round,LineJoin=LineJoin.Round})
        switch(index){
            case 0:g.DrawLines(pen,new Point[]{new Point(32,65),new Point(54,86),new Point(96,40)});break;
            case 1:using(var p=new GraphicsPath()){
                p.AddBezier(64,98,6,62,29,15,64,46);p.AddBezier(64,46,99,15,122,62,64,98);g.FillPath(b,p);
            }break;
            case 2:Star(g,b,56,68,36,4,.34f);Star(g,b,88,37,14,4,.36f);Star(g,b,92,88,10,4,.36f);break;
            case 3:g.FillPolygon(b,new Point[]{new Point(77,22),new Point(32,71),new Point(59,71),new Point(50,106),new Point(96,55),new Point(68,55)});break;
            case 4:g.DrawBezier(pen,64,64,13,0,13,128,64,64);g.DrawBezier(pen,64,64,115,0,115,128,64,64);break;
            case 5:g.DrawLine(pen,36,92,91,37);g.DrawLines(pen,new Point[]{new Point(45,37),new Point(91,37),new Point(91,83)});break;
            case 6:Star(g,b,64,65,42,5,.50f);break;
            case 7:g.DrawPolygon(pen,new Point[]{new Point(64,28),new Point(93,64),new Point(64,100),new Point(35,64)});break;
            case 8:g.FillEllipse(b,46,46,36,36);pen.Width=6;
                for(int i=0;i<8;i++){g.TranslateTransform(64,64);g.RotateTransform(45);g.TranslateTransform(-64,-64);g.DrawLine(pen,64,27,64,36);}break;
            case 9:using(var p=new GraphicsPath()){
                p.AddBezier(61,29,12,37,29,117,80,94);p.AddBezier(80,94,89,90,95,83,98,74);p.AddBezier(98,74,73,86,46,58,61,29);g.FillPath(b,p);
                Star(g,b,84,44,15,4,.36f);
            }break;
            case 10:pen.Width=7;g.DrawLines(pen,new Point[]{new Point(48,85),new Point(48,44),new Point(90,34),new Point(90,75)});g.FillEllipse(b,27,76,24,19);g.FillEllipse(b,69,66,24,19);break;
            case 11:g.DrawLine(pen,40,40,88,88);g.DrawLine(pen,88,40,40,88);break;
        }
    }
    static string[] palette={"00CFA9","FF4978","AF76FF","FF992E","27AEFF","4491FF","FFC12A","4CD1E8","FF8737","8480FF","E46EDB","FF6263"};
    static Bitmap Render(int px,int id){
        var image=new Bitmap(px,px,PixelFormat.Format32bppArgb);
        using(var g=Graphics.FromImage(image))
        using(var shape=Tile()){
            g.SmoothingMode=SmoothingMode.AntiAlias;
            g.ScaleTransform(px/128f,px/128f);
            Color top=C(id>=0?palette[id]:id==-2?"FF665B":id==-3?"AF8DFF":"25C6FF");
            Color bottom=C(id>=0?"101C3C":id==-2?"8B0D44":id==-3?"4126A9":"2521AD");
            using(var wash=new LinearGradientBrush(new Rectangle(2,2,124,124),top,bottom,63f)){
                if(id==-1)wash.InterpolationColors=new ColorBlend{Colors=new[]{top,C("1679FF"),C("3332CB"),C("742BD1")},Positions=new[]{0f,.46f,.78f,1f}};
                g.FillPath(wash,shape);
            }
            var saved=g.Save();g.SetClip(shape);
            using(var gloss=new LinearGradientBrush(new Rectangle(0,0,128,85),Color.FromArgb(122,255,255,255),Color.Transparent,85f))
                g.FillEllipse(gloss,-40,-52,198,111);
            using(var shine=new Pen(Color.FromArgb(68,255,255,255),1.6f))g.DrawBezier(shine,0,48,50,86,99,23,129,42);
            g.Restore(saved);
            using(var rim=new Pen(Color.FromArgb(155,210,245,255),2))g.DrawPath(rim,shape);
            if(id<0){
                int[] heights={20,46,80,46,20};
                for(int i=0;i<5;i++){
                    int x=22+i*21,y=64-heights[i]/2+6;
                    using(var shadow=new Pen(Color.FromArgb(55,2,18,103),15){StartCap=LineCap.Round,EndCap=LineCap.Round})
                    using(var pen=new Pen(Brushes.White,px<32?14:12){StartCap=LineCap.Round,EndCap=LineCap.Round}){
                        g.DrawLine(shadow,x,y+2,x,130-y);g.DrawLine(pen,x,y,x,128-y);
                    }
                }
            }else Symbol(g,id,Brushes.White);
        }
        return image;
    }
    static void IconFile(string path,int id){
        int[] sizes={16,20,24,32,40,48,64,96,128,256};
        var blocks=new List<byte[]>();
        foreach(int n in sizes)using(var b=Render(n,id))using(var s=new MemoryStream())using(var w=new BinaryWriter(s)){
            if(n>=128)b.Save(s,ImageFormat.Png);
            else{
                int mask=((n+31)/32)*4*n;
                w.Write(40);w.Write(n);w.Write(n*2);w.Write((ushort)1);w.Write((ushort)32);w.Write(0);w.Write(n*n*4+mask);w.Write(new byte[16]);
                for(int y=n-1;y>=0;y--)for(int x=0;x<n;x++)w.Write(b.GetPixel(x,y).ToArgb());
                w.Write(new byte[mask]);
            }
            blocks.Add(s.ToArray());
        }
        using(var w=new BinaryWriter(File.Create(path))){
            w.Write((ushort)0);w.Write((ushort)1);w.Write((ushort)sizes.Length);
            int start=6+16*sizes.Length;
            for(int i=0;i<sizes.Length;i++){
                w.Write((byte)sizes[i]);w.Write((byte)sizes[i]);w.Write((ushort)0);w.Write((ushort)1);w.Write((ushort)32);
                w.Write(blocks[i].Length);w.Write(start);start+=blocks[i].Length;
            }
            foreach(var data in blocks)w.Write(data);
        }
    }
    static void Main(string[] args){
        Directory.CreateDirectory(args[0]);Directory.SetCurrentDirectory(args[0]);
        IconFile("EVA01.ico",-1);IconFile("Recording.ico",-2);IconFile("Busy.ico",-3);
        using(var logo=Render(512,-1))logo.Save("EVA01.png",ImageFormat.Png);
        using(var sheet=new Bitmap(768,256))using(var g=Graphics.FromImage(sheet)){
            for(int i=0;i<12;i++)using(var tile=Render(128,i))g.DrawImageUnscaled(tile,i%6*128,i/6*128);
            sheet.Save("Reactions.png",ImageFormat.Png);
        }
    }
}
