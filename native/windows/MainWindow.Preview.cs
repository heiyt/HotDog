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
        var originalSize=AppWindow.Size;
        AppWindow.Resize(new Windows.Graphics.SizeInt32(1512,890));
        await Task.Delay(350);
        Require(Timeline.ActualWidth >= Root.ActualWidth-4 && Dock.ActualWidth >= Root.ActualWidth*.88,"wide chat fills window");
        Require(BubbleWidth>538 && BubbleWidth<Root.ActualWidth,"wide message measure");
        await Snapshot("chat-wide");
        AppWindow.Resize(originalSize);
        await Task.Delay(300);
        await OpenMemory();
        await Task.Delay(220);
        await Snapshot("memory");
        Require(state["memories"]!.AsArray().Count==2,"shared memory");
        await FinishPanel();

        await Call("save",new Dictionary<string,string>{
            ["services.seeduplex.key"]="NOT-A-REAL-KEY",
            ["voice.engine"]="seeduplex",
            ["services.chat.model"]="deepseek-chat",
            ["services.chat.url"]="https://example.invalid/chat/completions"
        });
        await Reload();
        Require(BadgeText=="DeepSeek · 待输入","model badge");
        Require(badgeActivity==Activity.Waiting,"configured chat uses green indicator");
        var service=state["services"]!["chat"]!;
        service["url"]="https://api.deepseek.com/chat/completions";
        TextStatus();
        Require(BadgeText=="DeepSeek · 缺密钥","missing key");
        Require(badgeActivity==Activity.Idle,"missing key stays gray");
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
        await CheckAsrSettings();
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
        foreach(var page in new[]{"语音","文字","声纹"})await Click(PageTabs,page);
        await Snapshot("speaker");
        await Click(PageTabs,"语音");
        await Snapshot("voice-classic");
        await Click(PageTabs,"角色");
        await Snapshot("narrow");
        HidePanel();
    }
    private async Task CheckAsrSettings()
    {
        const string url="https://example.invalid/audio/transcriptions";
        await Call("save",new Dictionary<string,string>{
            ["services.asr.url"]=url,["services.asr.model"]="test-file",
            ["voice.engine"]="classic",
            ["services.asr.key"]="TEST-FILE",["services.doubaoAsr.key"]="TEST-STREAM"
        });
        await Reload();
        // Start with each provider in turn. An abandoned removal must never
        // affect the saved key or the hidden provider's custom endpoint.
        foreach(bool startStreaming in new[]{false,true}){
            await OpenSettings();
            await Click(PageTabs,"语音");
            var page=(StackPanel)PageContent.Children[1];
            var group=page.Children.OfType<StackPanel>().Single();
            var engine=((StackPanel)((Border)page.Children[0]).Child).Children.OfType<ComboBox>().Single();
            Require(group.Children.Count==3 && group.Visibility==Visibility.Visible,"ASR, TTS and capture in voice settings");
            engine.SelectedIndex=1;
            Require(group.Visibility==Visibility.Collapsed,"real-time mode hides classic controls");
            engine.SelectedIndex=0;
            Require(group.Visibility==Visibility.Visible,"classic controls restored");
            var card=(StackPanel)((Border)group.Children[0]).Child;
            var selector=card.Children.OfType<ComboBox>().Single();
            var panes=card.Children.OfType<StackPanel>().ToArray();
            int active=startStreaming?1:0;
            Require(selector.SelectedIndex==active && panes[active].Visibility==Visibility.Visible,"saved ASR selection");
            Require(panes[1-active].Visibility==Visibility.Collapsed,"inactive ASR hidden");
            await Snapshot(startStreaming?"asr-streaming":"asr-file");
            await Click(panes[active],"移除密钥");
            selector.SelectedIndex=1-active;
            Require(panes[active].Visibility==Visibility.Collapsed && panes[1-active].Visibility==Visibility.Visible,
                "ASR panels switched");
            await Click(PageActions,"保存设置");
            var saved=await Call("state");
            Require(S(saved["voice"]?["asrProvider"])==(startStreaming?"file":"doubao"),"ASR provider saved");
            Require(Yes(saved["keyed"]?["asr"]) && Yes(saved["keyed"]?["doubaoAsr"]),"ASR keys preserved");
            Require(S(saved["services"]?["asr"]?["url"])==url,"ASR endpoint preserved");
        }
    }
    private async Task CheckVoicePreview()
    {
        // Exercise the same view bindings with simulated status, no mic or provider.
        var texture=Dog.Source;
        var cfg=state["voice"]!;
        var original=cfg.DeepClone();
        cfg["engine"]="seeduplex";
        cfg["seedWord"]="你好热狗";
        void Simulate(bool active,string phase,string summary,int level=0,string mood="neutral"){
            status=new JsonObject{["running"]=true,["active"]=active,["waiting"]=!active,["armed"]=phase.StartsWith("等待唤醒"),
                ["phase"]=phase,["summary"]=summary,["mood"]=mood,["level"]=level};
            UpdateVoice();
            if(TitleLabel.Text!=(active?"对话中":"等待唤醒") || !ReferenceEquals(texture,Dog.Source))
                throw new InvalidOperationException("语音状态或底图异常");
        }
        try{
            Simulate(false,"连接失败 · 即将返回待唤醒","异常");
            Require(BadgeText=="豆包 · 异常","error while returning to standby");
            Simulate(false,"正在准备语音","准备中");
            Require(BadgeText=="豆包 · 准备中","preparing badge");
            Simulate(false,"等待唤醒 · 你好热狗","待唤醒");
            await Task.Delay(270);
            await Snapshot("waiting");
            Require(BadgeText=="豆包 · 待唤醒","standby badge");
            Simulate(true,"我在听","聆听中");Require(BadgeText=="豆包 · 聆听中","listen badge");
            Simulate(true,"正在思考","思考中");Require(BadgeText=="豆包 · 思考中","think badge");
            Simulate(true,"正在说话","正在说话",80);
            await Task.Delay(180);
            await Snapshot("speech");
            Require(BadgeText=="豆包 · 正在说话","speaking badge");
            Require(Grin.Opacity==0 && MouthArt.Opacity==1,"double lip");
            cfg["engine"]="classic";
            cfg["wakeWord"]="你好热狗";
            Simulate(true,"正在识别","识别中");
            Require(BadgeText=="经典语音 · 识别中","ASR badge");
            cfg["asrProvider"]="doubao";
            Simulate(true,"正在识别","识别中");
            Require(BadgeText=="豆包识别 · 识别中","streaming ASR badge");
            Simulate(true,"没有识别到语音，请再说一次","异常");
            Require(BadgeText=="豆包识别 · 异常" && badgeActivity==Activity.Error,"ASR failure badge");
            cfg["asrProvider"]="file";
            int samples=0;
            var scales=new HashSet<double>();
            void Sample(object? o,object args){samples++;scales.Add(Jaw.ScaleY);}
            CompositionTarget.Rendering+=Sample;
            for(int i=0;i<40;i++){
                Simulate(true,"正在说话","正在说话",i%6*18,i<20?"happy":"neutral");
                await Task.Delay(40);
            }
            CompositionTarget.Rendering-=Sample;
            Simulate(false,"正在准备语音","准备中");
            Simulate(false,"等待唤醒 · 你好热狗","待唤醒");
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
