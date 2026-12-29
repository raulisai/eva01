using System;
using System.IO;
using System.Linq;
using System.Drawing;
using System.Diagnostics;
using System.Collections.Generic;
using System.Security.Cryptography;
using System.Text;
using System.Windows.Forms;

sealed partial class Tray {
    public sealed class Entry {
        public string Text {get;set;}
        public string Raw {get;set;}
        public DateTime When {get;set;}
        public bool Flag {get;set;}
        public int Duration {get;set;}
        public override string ToString(){
            string s=Text.Replace('\n',' ').Replace('\r',' ');
            return (Flag?"⚑  ":"")+When.ToLocalTime().ToString("dd MMM  HH:mm")+"    "+s.Substring(0,Math.Min(85,s.Length));
        }
    }
    readonly string dataDir=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"EVA01");
    string HistoryPath {get{return Path.Combine(dataDir,"dictations.dat");}}
    readonly List<Entry> history=new List<Entry>();
    readonly List<string> tasksLog=new List<string>();
    bool saveHistory,historyLoaded;
    int retention,recorded;
    string modelName,deviceName;
    Form panel;
    Action refresh;
    void InitHistory(Reply r){
        modelName=r.model;deviceName=r.device;
        retention=r.days;saveHistory=r.save;
        if(!saveHistory){history.Clear();historyLoaded=false;if(refresh!=null)refresh();return;}
        if(!historyLoaded){
            try{
                if(File.Exists(HistoryPath)){
                    var data=ProtectedData.Unprotect(File.ReadAllBytes(HistoryPath),null,DataProtectionScope.CurrentUser);
                    history.AddRange(json.Deserialize<List<Entry>>(Encoding.UTF8.GetString(data)));
                }
                historyLoaded=true;
            }catch(Exception ex){saveHistory=false;Alert("Historial no disponible. "+ex.Message);return;}
        }
        if(history.RemoveAll(x=>retention>0 && !x.Flag && (DateTime.UtcNow-x.When.ToUniversalTime()).TotalDays>=retention)>0)SaveHistory();
        if(refresh!=null)refresh();
    }
    void SaveHistory(){
        if(!saveHistory)return;
        try{
            Directory.CreateDirectory(dataDir);
            var encoded=Encoding.UTF8.GetBytes(json.Serialize(history));
            string temp=HistoryPath+".tmp";
            File.WriteAllBytes(temp,ProtectedData.Protect(encoded,null,DataProtectionScope.CurrentUser));
            if(File.Exists(HistoryPath))File.Replace(temp,HistoryPath,null);else File.Move(temp,HistoryPath);
        }catch(Exception e){Alert("No se pudo guardar el historial. "+e.Message);}
        if(refresh!=null)refresh();
    }
    void Remember(Reply r){
        if(!saveHistory || r.raw==null || String.IsNullOrWhiteSpace(r.text))return;
        history.Insert(0,new Entry{Text=r.text,Raw=r.raw,When=DateTime.UtcNow,Duration=recorded});
        if(history.Count>300)history.RemoveRange(300,history.Count-300);
        SaveHistory();
    }
    void FlagLast(){
        if(history.Count==0){Alert("Todavía no hay dictados guardados.");return;}
        history[0].Flag=true;SaveHistory();ShowPanel();
    }
    void Recent(ToolStripMenuItem menu){
        menu.DropDownItems.Clear();
        if(history.Count==0)menu.DropDownItems.Add(saveHistory?"Aún no hay dictados":"Historial desactivado").Enabled=false;
        foreach(var item in history.Take(8)){
            var entry=item;
            menu.DropDownItems.Add(entry.ToString().Replace("&","&&"),null,delegate{CopyText(entry.Text);});
        }
        menu.DropDownItems.Add("Ver todos…",null,delegate{ShowPanel();});
    }
    void CopyText(string text){
        try{Clipboard.SetText(text);}catch(Exception ex){Alert(ex.Message);}
    }
    void LogTask(string text){
        tasksLog.Insert(0,DateTime.Now.ToString("HH:mm")+"   "+text);
        if(tasksLog.Count>20)tasksLog.RemoveAt(20);
        if(refresh!=null)refresh();
    }
    static Button ButtonFor(string title,Action action){
        var b=new Button{Text=title,AutoSize=true,Height=32,Padding=new Padding(6,0,6,0)};
        Glass.ButtonStyle(b);b.Click+=delegate{action();};return b;
    }
    void ShowPanel(){
        if(holding){Alert("Termina el dictado antes de abrir el historial.");return;}
        if(panel!=null){panel.WindowState=FormWindowState.Normal;panel.Activate();return;}
        panel=new Form{Text="EVA01  ·  Panel",Size=new Size(850,630),MinimumSize=new Size(740,565),
            StartPosition=FormStartPosition.CenterScreen,Font=new Font("Segoe UI",10),Padding=new Padding(17)};
        Glass.Style(panel);
        var nav=new FlowLayoutPanel{Dock=DockStyle.Top,Height=55,BackColor=Color.Transparent,WrapContents=false};
        var page=new Panel{Dock=DockStyle.Fill,Padding=new Padding(16,12,16,10),BackColor=Color.Transparent};
        var taskPage=new Panel{Dock=DockStyle.Fill,Padding=new Padding(20),BackColor=Glass.Surface};
        var settings=new Panel{Dock=DockStyle.Fill,Padding=new Padding(22),BackColor=Glass.Surface};
        var pages=new[]{page,taskPage,settings};
        var titles=new[]{"Últimos dictados","Tareas","Sistema y ajustes"};
        Action<int> select=delegate(int current){
            for(int i=0;i<pages.Length;i++){
                pages[i].Visible=i==current;
                nav.Controls[i].BackColor=i==current?Glass.Blue:Glass.Frost;
            }
        };
        for(int i=0;i<pages.Length;i++){
            int index=i;
            Glass.Clip(pages[i],20);
            panel.Controls.Add(pages[i]);
            var tab=ButtonFor(titles[i],()=>select(index));
            tab.Padding=new Padding(15,2,15,2);
            nav.Controls.Add(tab);
        }
        var quick=ButtonFor("Reacciones",()=>ShowReactions(false));
        quick.Image=new Bitmap(Brand.Tile(2),19,19);
        quick.TextImageRelation=TextImageRelation.ImageBeforeText;
        nav.Controls.Add(quick);
        panel.Controls.Add(nav);
        select(0);
        var summary=new Label{Dock=DockStyle.Top,Height=42,Font=new Font("Segoe UI",12,FontStyle.Bold),BackColor=Glass.Surface,TextAlign=ContentAlignment.MiddleLeft,Padding=new Padding(12,0,0,0)};
        Glass.Clip(summary,14);
        var search=new TextBox{Dock=DockStyle.Top,BackColor=Glass.Frost,ForeColor=Glass.Ink,BorderStyle=BorderStyle.FixedSingle};
        var findLabel=new Label{Text="Buscar en el historial",Dock=DockStyle.Top,Height=32,TextAlign=ContentAlignment.MiddleLeft,Padding=new Padding(9,0,0,0),BackColor=Glass.Surface};
        var list=new ListBox{Dock=DockStyle.Fill,IntegralHeight=false,ItemHeight=34,DrawMode=DrawMode.OwnerDrawFixed,BackColor=Glass.Surface,ForeColor=Glass.Ink,BorderStyle=BorderStyle.None};
        var detail=new TextBox{Dock=DockStyle.Bottom,Height=125,Multiline=true,ReadOnly=true,ScrollBars=ScrollBars.Vertical,BackColor=Glass.Frost,ForeColor=Glass.Ink,BorderStyle=BorderStyle.None};
        list.DrawItem+=delegate(object sender,DrawItemEventArgs e){
            if(e.Index<0 || e.Index>=list.Items.Count)return;
            var box=Rectangle.Inflate(e.Bounds,-1,-2);
            e.Graphics.SmoothingMode=System.Drawing.Drawing2D.SmoothingMode.AntiAlias;
            using(var fill=new SolidBrush(Glass.Surface))e.Graphics.FillRectangle(fill,e.Bounds);
            using(var shape=Glass.Round(box,10))
            using(var brush=new SolidBrush((e.State&DrawItemState.Selected)!=0?Glass.Blue:Glass.Frost))
                e.Graphics.FillPath(brush,shape);
            TextRenderer.DrawText(e.Graphics,list.Items[e.Index].ToString(),list.Font,Rectangle.Inflate(box,-10,0),Glass.Ink,
                TextFormatFlags.VerticalCenter|TextFormatFlags.EndEllipsis|TextFormatFlags.SingleLine|TextFormatFlags.NoPrefix);
        };
        var previewBox=new Panel{Dock=DockStyle.Bottom,Height=117,Padding=new Padding(12),BackColor=Glass.Frost};
        Glass.Clip(previewBox,13);detail.Dock=DockStyle.Fill;previewBox.Controls.Add(detail);
        var buttons=new FlowLayoutPanel{Dock=DockStyle.Bottom,Height=48,Padding=new Padding(0,6,0,0)};
        var raw=new CheckBox{Text="Mostrar transcripción original",BackColor=Glass.Surface,Padding=new Padding(8,0,0,0),AutoSize=false,Dock=DockStyle.Bottom,Height=34};
        var flagged=new CheckBox{Text="Solo marcados para revisar",BackColor=Glass.Surface,Padding=new Padding(8,0,0,0),AutoSize=false,Height=34,Dock=DockStyle.Top};
        var records=new Panel{Dock=DockStyle.Fill,BackColor=Glass.Surface,Padding=new Padding(10,2,10,3)};
        Glass.Clip(records,15);
        records.Controls.AddRange(new Control[]{list,flagged,search,findLabel,raw});
        page.Controls.AddRange(new Control[]{records,new Panel{Dock=DockStyle.Top,Height=10},summary,new Panel{Dock=DockStyle.Bottom,Height=10},previewBox,buttons});
        var taskText=new TextBox{Dock=DockStyle.Fill,ReadOnly=true,Multiline=true,ScrollBars=ScrollBars.Vertical,BackColor=Glass.Surface,ForeColor=Glass.Ink,BorderStyle=BorderStyle.None};
        taskPage.Controls.Add(taskText);
        var system=new Label{Dock=DockStyle.Fill};
        var actions=new FlowLayoutPanel{Dock=DockStyle.Bottom,Height=98,AutoScroll=true};
        settings.Controls.AddRange(new Control[]{system,actions});
        actions.Controls.Add(ButtonFor("Cambiar atajo",ChooseShortcut));
        actions.Controls.Add(ButtonFor("Micrófono",()=>Process.Start("ms-settings:sound")));
        actions.Controls.Add(ButtonFor("Órdenes y ajustes",delegate{
            Directory.CreateDirectory(dataDir);
            string path=Path.Combine(dataDir,"config.toml");
            if(!File.Exists(path))File.WriteAllText(path,"# EVA01\r\n[history]\r\nsave_transcripts = true\r\nkeep_days = 30\r\n\r\n# [[commands]]\r\n# say = \"mi saludo\"\r\n# insert = \"Buenos días\"\r\n");
            Process.Start(Path.Combine(Environment.SystemDirectory,"notepad.exe"),"\""+path+"\"");
        }));
        actions.Controls.Add(ButtonFor("Diccionario",delegate{
            Directory.CreateDirectory(dataDir);
            string path=Path.Combine(dataDir,"dictionary.txt");
            if(!File.Exists(path))File.WriteAllText(path,"");
            Process.Start(Path.Combine(Environment.SystemDirectory,"notepad.exe"),"\"" + path + "\"");
        }));
        actions.Controls.Add(ButtonFor("Aplicar y reiniciar motor",delegate{if(!holding && !editing){Stop();Launch();}}));
        actions.Controls.Add(ButtonFor("Diagnóstico",delegate{Process.Start(new ProcessStartInfo("powershell.exe","-NoProfile -NoExit -Command \"& '.\\eva-windows.exe' doctor\""){WorkingDirectory=home});}));
        Action preview=delegate{
            var item=list.SelectedItem as Entry;
            detail.Text=item==null?"":raw.Checked?item.Raw:item.Text;
        };
        refresh=delegate{
            var selected=list.SelectedItem;
            list.BeginUpdate();list.Items.Clear();
            foreach(var item in history.Where(x=>(!flagged.Checked||x.Flag) && x.Text.IndexOf(search.Text,StringComparison.CurrentCultureIgnoreCase)>=0))list.Items.Add(item);
            if(selected!=null && list.Items.Contains(selected))list.SelectedItem=selected;
            else if(list.Items.Count>0)list.SelectedIndex=0;
            list.EndUpdate();preview();
            var today=history.Where(x=>x.When.ToLocalTime().Date==DateTime.Today).ToList();
            summary.Text=!saveHistory?"Historial desactivado":history.Count==0?"Tu próximo dictado aparecerá aquí":"Hoy    "+today.Count+(today.Count==1?" dictado":" dictados")+"    ·    "+today.Sum(x=>x.Text.Split((char[])null,StringSplitOptions.RemoveEmptyEntries).Length)+" palabras    ·    "+today.Sum(x=>x.Duration)/1000+" s";
            taskText.Text=(runningAgent?"Agente en curso":"Sin tareas activas")+"\r\n\r\n"+String.Join("\r\n\r\n",tasksLog);
            system.Text="Motor   "+modelName+"\r\nMicrófono   "+deviceName+"\r\n\r\nClic para iniciar y terminar   ·   " + ReadyMessage + "   ·   Esc cancela\r\n\r\nHistorial   "+(saveHistory?"Cifrado para tu cuenta":"Desactivado")+"   ·   Hasta 300 entradas\r\nConservación   "+(retention==0?"Sin límite de días":retention+" días")+"\r\n\r\nEl audio no se guarda. Edita config.toml y reinicia el motor para aplicar cambios.";
        };
        search.TextChanged+=delegate{refresh();};flagged.CheckedChanged+=delegate{refresh();};
        list.SelectedIndexChanged+=delegate{preview();};raw.CheckedChanged+=delegate{preview();};
        buttons.Controls.Add(ButtonFor("Copiar",delegate{if(detail.TextLength>0)CopyText(detail.Text);}));
        buttons.Controls.Add(ButtonFor("Marcar / desmarcar",delegate{var e=list.SelectedItem as Entry;if(e!=null){e.Flag=!e.Flag;SaveHistory();}}));
        buttons.Controls.Add(ButtonFor("Eliminar",delegate{var e=list.SelectedItem as Entry;if(e!=null && Approve("¿Eliminar este dictado?")){history.Remove(e);SaveHistory();}}));
        buttons.Controls.Add(ButtonFor("Vaciar historial",delegate{if(Approve("¿Eliminar todos los dictados guardados?")){history.Clear();SaveHistory();}}));
        panel.FormClosed+=delegate{panel=null;refresh=null;};
        refresh();panel.Show();
    }
}
