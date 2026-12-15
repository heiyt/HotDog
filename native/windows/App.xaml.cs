using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;

namespace HotDog;

public partial class App : Application
{
    private MainWindow? window;
    public App() => InitializeComponent();
    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
#if PREVIEW
        UnhandledException+=(_,e)=>File.WriteAllText(Path.Combine(AppContext.BaseDirectory,"unhandled.txt"),e.Exception.ToString());
        try{
#endif
        window = new MainWindow();
        window.Activate();
#if PREVIEW
        }catch(Exception ex){File.WriteAllText(Path.Combine(AppContext.BaseDirectory,"failure.txt"),ex.ToString());throw;}
#endif
    }
}

internal static class Core
{
    private const string Lib = "hotdog_runtime.dll";
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern IntPtr hotdog_call([MarshalAs(UnmanagedType.LPUTF8Str)]string dir, [MarshalAs(UnmanagedType.LPUTF8Str)]string request);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void hotdog_free(IntPtr ptr);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void hotdog_close();
    private static string DirectoryPath()
    {
        string[] args = Environment.GetCommandLineArgs();
        int i = Array.IndexOf(args, "--data-dir");
        return i >= 0 && i+1 < args.Length ? Path.GetFullPath(args[i+1]) :
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),"热狗");
    }
    internal static Task<JsonNode> Call(string route, object? data = null) => Task.Run(() =>
    {
        var ptr = hotdog_call(DirectoryPath(), JsonSerializer.Serialize(new {route, data}));
        try
        {
            var reply = JsonNode.Parse(Marshal.PtrToStringUTF8(ptr)!)!;
            if (reply["error"] is JsonNode err) throw new InvalidOperationException(err.ToString());
            return reply["data"] ?? new JsonObject();
        }
        finally { hotdog_free(ptr); }
    });
}
