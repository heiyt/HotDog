#if PREVIEW
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Automation.Provider;
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json.Nodes;
using System.Threading.Tasks;
using Windows.Storage.Streams;
using static HotDog.Core;

namespace HotDog;

// Isolated UI smoke tests. This entire file is excluded from production.
public sealed partial class MainWindow
{
    private string BadgeText => Model.Text+" "+ModelPhase.Text;
    private ContentDialog? previewDialog;
    private static void Require(bool ok,string scenario)
    {
        if(!ok)throw new InvalidOperationException(scenario);
    }
    private static IEnumerable<Button> Buttons(DependencyObject root)
    {
        if(root is Button button && button.Visibility==Visibility.Visible)yield return button;
        for(int i=0;i<VisualTreeHelper.GetChildrenCount(root);i++)
            foreach(var child in Buttons(VisualTreeHelper.GetChild(root,i)))yield return child;
    }
    private static async Task Click(DependencyObject root,string label)
    {
        var button=Buttons(root).FirstOrDefault(b=>b.Content as string==label ||
            Microsoft.UI.Xaml.Automation.AutomationProperties.GetName(b)==label)
            ?? throw new InvalidOperationException("没有找到按钮 "+label);
        ((IInvokeProvider)new ButtonAutomationPeer(button)).Invoke();
        await Task.Delay(280);
    }
    private async Task CheckPreview()
    {
        try{
            timer.Stop();
            ++voiceEpoch;
            Require(Array.IndexOf(Environment.GetCommandLineArgs(),"--data-dir")>=0,"Use isolated profile");
            Require(WakeWord=="","Preview must not enable the mic");
            bool fixtures=Environment.GetEnvironmentVariable("HOTDOG_PREVIEW_FIXTURES")=="1";
            await Task.Delay(720);
            await Snapshot("welcome");
            await Switch(true);
            await Task.Delay(330);
            await Snapshot("voice");
            await CheckVoicePreview();
            await Switch(false);
            await OpenSettings();
            await Task.Delay(320);
            await Snapshot("settings");
            HidePanel();
            if(fixtures)await CheckForms();
            File.WriteAllText(Path.Combine(AppContext.BaseDirectory,"checks-ok.txt"),"Screens and animation passed");
        }catch(Exception ex){
            File.WriteAllText(Path.Combine(AppContext.BaseDirectory,"checks-error.txt"),ex.ToString());
        }finally{Close();}
    }
    private async Task CheckForms()
    {
        // Only the local memory command. No external requests or real credentials.
        Entry.Text="记住：我喜欢打篮球";
        await SendOrStop();
        await SelectChat("chat-new");
        Entry.Text="记住：我想学一首新歌";
        await SendOrStop();
        await OpenHistory();
        await Task.Delay(240);
        await Snapshot("history");
        await Click(PageContent,"重命名");
        Require(previewDialog!=null && modal,"rename dialog");
        var form=(StackPanel)((ScrollViewer)previewDialog!.Content).Content;
        var name=(TextBox)form.Children[0];
        name.Text="周末的篮球计划";
        await Click(previewDialog,"保存");
        Require(S((await Call("chats"))[0]?["title"])==name.Text,"rename save");
        await Snapshot("renamed");
        await Click(PageContent,"重命名");
        await Click(previewDialog!,"取消");
        Require(!modal && S((await Call("chats"))[0]?["title"])==name.Text,"rename cancel");
        await Click(PageContent,"打开");
        Require(S(state["chatTitle"])==name.Text,"rename survives open");
        await Snapshot("chat");
        await OpenMemory();
        await Task.Delay(220);
        await Snapshot("memory");
        Require(state["memories"]!.AsArray().Count==2,"shared memory");
        await FinishPanel();

        await Call("save",new Dictionary<string,string>{
            ["services.seeduplex.key"]="NOT-A-REAL-KEY",
            ["services.chat.model"]="deepseek-chat",
            ["services.chat.url"]="https://example.invalid/chat/completions"
        });
        await Reload();
        Require(BadgeText=="DeepSeek · 待输入","model badge");
        var service=state["services"]!["chat"]!;
        service["url"]="https://api.deepseek.com/chat/completions";
        TextStatus();
        Require(BadgeText=="DeepSeek · 缺密钥","missing key");
        service["model"]="长模型名也不会让当前的状态被截断";
        request="test-only";
        TextStatus();
        Require(ModelPhase.Text=="· 思考中" && Model.Text==S(service["model"]),"long model and busy phase");
        request=null;
        await Reload();
        Require(BadgeText=="DeepSeek · 待输入","idle after busy");
        await OpenSettings();
        await Click(PageTabs,"语音");
        await Snapshot("voice-settings");
        await Click(PageContent,"移除密钥");
        await Snapshot("remove");
        await Click(PageContent,"撤销移除");
        await Click(PageActions,"保存设置");
        Require(Yes((await Call("state"))["keyed"]?["seeduplex"]),"undo removal");
        await OpenSettings();
        await Click(PageTabs,"语音");
        await Click(PageContent,"移除密钥");
        await Click(PageActions,"取消");
        Require(Yes((await Call("state"))["keyed"]?["seeduplex"]),"cancel removal");
        await OpenSettings();
        await Click(PageTabs,"语音");
        await Click(PageContent,"移除密钥");
        await Click(PageActions,"保存设置");
        await Click(previewDialog!,"取消");
        Require(Yes((await Call("state"))["keyed"]?["seeduplex"]),"cancel confirmation");
        await Click(PageActions,"保存设置");
        await Click(previewDialog!,"移除并保存");
        Require(!Yes((await Call("state"))["keyed"]?["seeduplex"]),"remove on save");
        AppWindow.Resize(new Windows.Graphics.SizeInt32(396,640));
        await Task.Delay(290);
        await Snapshot("narrow-chat");
        await OpenHistory();
        await Task.Delay(240);
        await Snapshot("narrow-history");
        await Click(PageContent,"删除聊天");
        await Click(previewDialog!,"取消");
        Require((await Call("state"))["messages"]!.AsArray().Count>0,"keep current chat");
        await Click(PageContent,"删除聊天");
        await Click(previewDialog!,"删除");
        Require((await Call("state"))["messages"]!.AsArray().Count==0,"clear current chat");
        await OpenSettings();
        foreach(var page in new[]{"语音","文字模型","经典语音","角色"})await Click(PageTabs,page);
        await Snapshot("narrow");
        HidePanel();
    }
    private async Task CheckVoicePreview()
    {
        // Exercise the same view bindings with simulated status, no mic or provider.
        var texture=Dog.Source;
        var cfg=state["voice"]!;
        var original=cfg.DeepClone();
        cfg["engine"]="seeduplex";
        cfg["seedWord"]="你好热狗";
        void Simulate(bool active,string phase,int level=0,string mood="neutral"){
            status=new JsonObject{["running"]=true,["active"]=active,["waiting"]=!active,["armed"]=phase.StartsWith("等待唤醒"),
                ["phase"]=phase,["mood"]=mood,["level"]=level};
            UpdateVoice();
            if(TitleLabel.Text!=(active?"对话中":"等待唤醒") || !ReferenceEquals(texture,Dog.Source))
                throw new InvalidOperationException("语音状态或底图异常");
        }
        try{
            Simulate(false,"连接失败 · 即将返回待唤醒");
            Require(BadgeText=="豆包 · 异常","error while returning to standby");
            Simulate(false,"正在准备语音");
            Require(BadgeText=="豆包 · 准备中","preparing badge");
            Simulate(false,"等待唤醒 · 你好热狗");
            await Task.Delay(270);
            await Snapshot("waiting");
            Require(BadgeText=="豆包 · 待唤醒","standby badge");
            Simulate(true,"我在听");Require(BadgeText=="豆包 · 聆听中","listen badge");
            Simulate(true,"正在思考");Require(BadgeText=="豆包 · 思考中","think badge");
            Simulate(true,"正在说话",80);
            await Task.Delay(180);
            await Snapshot("speech");
            Require(BadgeText=="豆包 · 正在说话","speaking badge");
            Require(Grin.Opacity==0 && MouthArt.Opacity==1,"double lip");
            cfg["engine"]="classic";
            cfg["wakeWord"]="你好热狗";
            Simulate(true,"正在识别");
            Require(BadgeText=="经典语音 · 识别中","ASR badge");
            int samples=0;
            var scales=new HashSet<double>();
            void Sample(object? o,object args){samples++;scales.Add(Jaw.ScaleY);}
            CompositionTarget.Rendering+=Sample;
            for(int i=0;i<40;i++){
                Simulate(true,"正在说话",i%6*18,i<20?"happy":"neutral");
                await Task.Delay(40);
            }
            CompositionTarget.Rendering-=Sample;
            Simulate(false,"正在准备语音");
            Simulate(false,"等待唤醒 · 你好热狗");
            await Task.Delay(500);
            File.WriteAllText(Path.Combine(AppContext.BaseDirectory,"animation.txt"),
                $"frames={samples} jawPositions={scales.Count} resting={Jaw.ScaleY} textureUnchanged={ReferenceEquals(texture,Dog.Source)}");
            if(scales.Count<4 || Jaw.ScaleY!=0)throw new InvalidOperationException("口型动画异常");

        }finally{state["voice"]=original;}
    }
    private async Task Snapshot(string name)
    {
        var image=new RenderTargetBitmap();
        await image.RenderAsync(Root);
        var pixels=await image.GetPixelsAsync();
        byte[] data=new byte[pixels.Length];
        DataReader.FromBuffer(pixels).ReadBytes(data);
        using var output=new InMemoryRandomAccessStream();
        var encoder=await Windows.Graphics.Imaging.BitmapEncoder.CreateAsync(Windows.Graphics.Imaging.BitmapEncoder.PngEncoderId,output);
        encoder.SetPixelData(Windows.Graphics.Imaging.BitmapPixelFormat.Bgra8,Windows.Graphics.Imaging.BitmapAlphaMode.Premultiplied,(uint)image.PixelWidth,(uint)image.PixelHeight,96,96,data);
        await encoder.FlushAsync();
        output.Seek(0);
        using var file=File.Create(Path.Combine(AppContext.BaseDirectory,name+".png"));
        await output.AsStreamForRead().CopyToAsync(file);
    }

}
#endif
