using System;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Automation;
using System.Windows.Forms;

sealed partial class Tray {
    static Reply Request(string mode, object input) {
        var codec=new JavaScriptSerializer();
        var info=new ProcessStartInfo(Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"eva-windows.exe"),mode){
            UseShellExecute=false,CreateNoWindow=true,RedirectStandardInput=true,
            RedirectStandardOutput=true,StandardOutputEncoding=Encoding.UTF8
        };
        string settings=Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"codex.path");
        if(File.Exists(settings)){
            string path=File.ReadAllText(settings).Trim();
            if(File.Exists(path)) info.EnvironmentVariables["EVA_CODEX"]=path;
        }
        using(var p=Process.Start(info)){
            byte[] bytes=Encoding.UTF8.GetBytes(codec.Serialize(input));
            p.StandardInput.BaseStream.Write(bytes,0,bytes.Length);
            p.StandardInput.Close();
            string result=p.StandardOutput.ReadToEnd();
            p.WaitForExit();
            var r=codec.Deserialize<Reply>(result);
            if(r==null || r.kind=="error" || p.ExitCode!=0)
                throw new InvalidOperationException(r==null?"El motor terminó sin respuesta.":r.text);
            return r;
        }
    }

    static string Selected(AutomationElement element){
        object pattern;
        if(!element.TryGetCurrentPattern(TextPattern.Pattern,out pattern))
            throw new InvalidOperationException("La aplicación no expone la selección a Windows.");
        var ranges=((TextPattern)pattern).GetSelection();
        if(ranges.Length!=1)throw new InvalidOperationException("Selecciona un fragmento de texto.");
        string text=ranges[0].GetText(24001);
        if(String.IsNullOrWhiteSpace(text)||text.Length>24000)
            throw new InvalidOperationException("Selecciona un fragmento de hasta 24000 caracteres.");
        return text;
    }
    static bool Approve(string action){
        return MessageBox.Show(action,"EVA01",MessageBoxButtons.YesNo,MessageBoxIcon.Question,
            MessageBoxDefaultButton.Button2,MessageBoxOptions.DefaultDesktopOnly)==DialogResult.Yes;
    }
    bool editing, runningAgent;
    async void Edit(string instruction){
        try {
            editing=true;
            Status("Editando con Ollama…");
            var original=field;
            var window=target;
            if(GetForegroundWindow()!=window || !Automation.Compare(original,SafeField()))throw new InvalidOperationException("El foco cambió.");
            string text=Selected(original);
            var reply=await Task.Run(()=>Request("edit",new {text,instruction}));
            if(exiting || !Approve("¿Reemplazar la selección por esta propuesta?\n\n"+reply.text))return;
            await Task.Delay(180);
            if(GetForegroundWindow()!=window || !Automation.Compare(original,SafeField()) || Selected(original)!=text)
                throw new InvalidOperationException("La selección cambió. Se canceló la edición.");
            Inject(reply.text,0);
        }catch(Exception ex){if(!exiting)Alert(ex.Message);}
        finally{editing=false;if(!exiting){ready=worker!=null && !worker.HasExited;Status(ready?ReadyMessage:"Motor detenido");}}
    }
    async void Agent(Reply r){
        if(runningAgent){Alert("Hay una tarea en curso.");return;}
        if(String.IsNullOrEmpty(r.provider)){Alert("Indica Codex o Claude.");return;}
        using(var picker=new FolderBrowserDialog{Description="Selecciona el repositorio Git para "+r.provider,ShowNewFolderButton=false}){
            if(picker.ShowDialog()!=DialogResult.OK)return;
            string project=picker.SelectedPath;
            if(!Approve("¿Enviar a "+r.provider+" esta tarea en "+project+"?\n\n"+r.text))return;
            try {
                runningAgent=true;LogTask(r.provider+" · "+r.text);
                tray.ShowBalloonTip(3000,"EVA01","Tarea enviada a "+r.provider,ToolTipIcon.Info);
                var result=await Task.Run(()=>Request("agent",new {r.text,r.provider,project}));
                if(!exiting)LogTask(result.text);if(!exiting)MessageBox.Show(result.text,"EVA01 · "+r.provider);
            }catch(Exception ex){if(!exiting)Alert(ex.Message);}
            finally{runningAgent=false;if(refresh!=null)refresh();}
        }
    }
}
