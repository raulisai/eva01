using System;
using System.Runtime.InteropServices;

// How loud the default microphone is right now (0 to 1), for the voice bars:
// Windows measures it for whoever is recording.
sealed class Microphone {
    [ComImport,Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class Devices{}
    [ComImport,Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IDevices{
        int EnumAudioEndpoints(int flow,int state,out IntPtr list);
        [PreserveSig] int GetDefaultAudioEndpoint(int flow,int role,out IDevice device);
    }
    [ComImport,Guid("D666063F-1587-4E43-81F1-B948E807363F"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IDevice{
        [PreserveSig] int Activate(ref Guid id,int context,IntPtr parameters,[MarshalAs(UnmanagedType.IUnknown)] out object found);
    }
    [ComImport,Guid("C02216F6-8C67-4B5B-9D00-D008E73E0064"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IMeter{
        [PreserveSig] int GetPeakValue(out float peak);
    }
    IMeter meter;
    // The default microphone may have changed since the last recording.
    public void Open(){
        meter=null;
        try{
            IDevice device;object found;
            var id=typeof(IMeter).GUID;
            if(((IDevices)new Devices()).GetDefaultAudioEndpoint(1,0,out device)==0 && device.Activate(ref id,23,IntPtr.Zero,out found)==0)
                meter=(IMeter)found;
        }catch(COMException){}catch(InvalidCastException){}
    }
    public float Level(){
        float peak=0;
        return meter!=null && meter.GetPeakValue(out peak)==0?peak:0;
    }
}
