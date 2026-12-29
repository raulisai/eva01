using System;
using System.Drawing;
using System.IO;
using System.Windows.Forms;

sealed partial class Tray {
    int shortcutId;
    uint modifiers;
    readonly string[] combinations={"Sin modificador","Alt","Ctrl","Ctrl + Alt","Mayús","Alt + Mayús","Ctrl + Mayús","Ctrl + Alt + Mayús"};
    string ShortcutFile {get{return Path.Combine(dataDir,"shortcut.txt");}}
    string ReadyMessage {get{
        if(Hotkey==0)return "Clic para dictar";
        return "Mantén "+(modifiers==0?"":combinations[modifiers]+" + ")+(Hotkey==32?"Espacio":((Keys)Hotkey).ToString())+" para hablar";
    }}
    bool BindShortcut(uint mods,int key,bool persist){
        if(mods>7 || !(key>=112 && key<=122 || mods>0 && (key==32 || key>=65 && key<=90)))return false;
        if(Hotkey==key && modifiers==mods)return true;
        int next=shortcutId==1?2:1;
        if(!RegisterHotKey(Handle,next,mods|0x4000,key))return false;
        if(persist){
            try{
                Directory.CreateDirectory(dataDir);
                File.WriteAllText(ShortcutFile+".tmp",mods+" "+key);
                if(File.Exists(ShortcutFile))File.Replace(ShortcutFile+".tmp",ShortcutFile,null);
                else File.Move(ShortcutFile+".tmp",ShortcutFile);
            }catch{UnregisterHotKey(Handle,next);throw;}
        }
        if(shortcutId!=0)UnregisterHotKey(Handle,shortcutId);
        shortcutId=next;modifiers=mods;Hotkey=key;
        return true;
    }
    void LoadShortcut(){
        uint mods=1;int key=32;
        try{
            if(File.Exists(ShortcutFile)){
                var values=File.ReadAllText(ShortcutFile).Trim().Split(' ');
                if(values.Length==2){mods=uint.Parse(values[0]);key=int.Parse(values[1]);}
            }
            if(!BindShortcut(mods,key,false))lastError="Atajo ocupado. Elige otro en Sistema y ajustes.";
        }catch(Exception ex){lastError=ex.Message;}
    }
    void ChooseShortcut(){
        if(holding || editing)return;
        using(var form=new Form{Text="Atajo de dictado",ClientSize=new Size(405,176),Font=new Font("Segoe UI",10),
            FormBorderStyle=FormBorderStyle.FixedDialog,StartPosition=FormStartPosition.CenterScreen,MaximizeBox=false,MinimizeBox=false}){
            Glass.Style(form);
            var mods=new ComboBox{Left=18,Top=54,Width=218,DropDownStyle=ComboBoxStyle.DropDownList};
            var key=new ComboBox{Left=250,Top=54,Width=132,DropDownStyle=ComboBoxStyle.DropDownList};
            mods.Items.AddRange(combinations);
            mods.SelectedIndex=Hotkey==0?1:(int)modifiers;
            key.Items.Add("Espacio");
            for(int i=112;i<=122;i++)key.Items.Add(((Keys)i).ToString());
            for(char c='A';c<='Z';c++)key.Items.Add(c.ToString());
            key.SelectedItem=Hotkey==0||Hotkey==32?"Espacio":((Keys)Hotkey).ToString();
            foreach(var combo in new[]{mods,key}){combo.FlatStyle=FlatStyle.Flat;combo.BackColor=Glass.Frost;combo.ForeColor=Glass.Ink;}
            var save=ButtonFor("Guardar",delegate{
                int code=key.SelectedIndex==0?32:(int)(Keys)Enum.Parse(typeof(Keys),key.Text);
                try{
                    if(!BindShortcut((uint)mods.SelectedIndex,code,true)){
                        MessageBox.Show("Atajo no disponible. Para letras o espacio añade un modificador.","EVA01");return;
                    }
                    if(ready)Status(ReadyMessage);
                    if(refresh!=null)refresh();
                    form.Close();
                }catch(Exception ex){MessageBox.Show(ex.Message,"EVA01");}
            });
            save.BackColor=Glass.Blue;save.Location=new Point(287,119);
            form.Controls.AddRange(new Control[]{new Label{BackColor=Glass.Surface,Padding=new Padding(6,4,0,0),Height=30,Text="Mantén el atajo para hablar y suelta para escribir.",Left=18,Top=16,Width=380},mods,key,save});
            form.AcceptButton=save;
            form.ShowDialog();
        }
    }
}
