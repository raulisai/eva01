using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Text;
using System.Web.Script.Serialization;
using System.Windows.Automation;

sealed partial class Tray {
    static object Tool(string name,string description,params string[] required){
        var properties=new Dictionary<string,object>();
        foreach(string key in required)properties[key]=new {type="string",minLength=1};
        return new {name,description,inputSchema=new {type="object",properties,required,additionalProperties=false}};
    }
    static string Call(string name,dynamic args){
        if(name=="rewrite_text")return Request("mcp-edit",new {text=(string)args["text"],instruction=(string)args["instruction"]}).text;
        if(name=="open_app"){
            Request("mcp-open",new {});
            string app=args["name"];
            var index=new Dictionary<string,string>(StringComparer.OrdinalIgnoreCase);
            Scan(Environment.GetFolderPath(Environment.SpecialFolder.CommonPrograms),index,0);
            Scan(Environment.GetFolderPath(Environment.SpecialFolder.Programs),index,0);
            if(!index.ContainsKey(app) || !Approve("MCP solicita abrir "+index[app]))throw new Exception("Aplicación desconocida o solicitud cancelada.");
            Process.Start(new ProcessStartInfo(index[app]){UseShellExecute=true});
            return "Aplicación abierta.";
        }
        if(name!="insert_text" && name!="read_selection")throw new Exception("Herramienta desconocida.");
        bool read=name=="read_selection";
        Request(read?"mcp-read":"mcp-insert",new {});
        IntPtr window=GetForegroundWindow();
        var element=SafeField();
        string text=read?Selected(element):(string)args["text"];
        if(String.IsNullOrWhiteSpace(text) || text.Length>4000 || text.IndexOf('\0')>=0)throw new Exception("Texto no válido o demasiado largo.");
        string title=AutomationElement.FromHandle(window).Current.Name;
        if(!Approve((read?"¿Compartir esta selección con el cliente MCP?":"¿Insertar este texto?")+"\n"+title+"\n\n"+text))
            throw new Exception("Cancelado.");
        System.Threading.Thread.Sleep(180);
        if(GetForegroundWindow()!=window || !Automation.Compare(element,SafeField()))throw new Exception("El foco cambió.");
        if(read)return text;
        Inject(text,0);
        return "Texto enviado.";
    }
    public static void Serve(){
        Console.InputEncoding=new UTF8Encoding(false);
        Console.OutputEncoding=new UTF8Encoding(false);
        var codec=new JavaScriptSerializer();
        string line;
        while((line=Console.ReadLine())!=null){
            object id=null;
            try{
                var req=codec.Deserialize<Dictionary<string,object>>(line);
                if(!req.TryGetValue("id",out id))continue;
                object result;
                switch((string)req["method"]){
                    case "initialize":
                        result=new {protocolVersion="2025-06-18",capabilities=new {tools=new {}},serverInfo=new {name="eva01-windows",version="0.2.0"}};
                        break;
                    case "ping": result=new {};break;
                    case "tools/list":result=new {tools=new[]{
                        Tool("rewrite_text","Reescribe un texto con Ollama local.","text","instruction"),
                        Tool("open_app","Abre una aplicación del menú Inicio con permiso.","name"),
                        Tool("insert_text","Escribe en el campo activo con permiso.","text"),
                        Tool("read_selection","Lee la selección activa con permiso.")}};break;
                    case "tools/call":
                        try{
                            dynamic p=req["params"];
                            string output=Call((string)p["name"],p["arguments"]);
                            result=new {content=new[]{new {type="text",text=output}}};
                        }catch(Exception e){result=new {isError=true,content=new[]{new {type="text",text=e.Message}}};}
                        break;
                    default:
                        Console.WriteLine(codec.Serialize(new {jsonrpc="2.0",id,error=new {code=-32601,message="Método desconocido"}}));
                        continue;
                }
                Console.WriteLine(codec.Serialize(new {jsonrpc="2.0",id,result}));
            }catch(Exception){Console.WriteLine(codec.Serialize(new {jsonrpc="2.0",id,error=new {code=-32600,message="Solicitud inválida"}}));}
        }
    }
}
class Mcp {
    [STAThread] static void Main(){Tray.Serve();}
}
