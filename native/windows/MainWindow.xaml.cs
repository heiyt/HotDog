using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Input;
using System;
using System.IO;
using System.Text.Json.Nodes;
using System.Threading.Tasks;
using Windows.System;
using static HotDog.Core;
using static Microsoft.UI.Xaml.Visibility;

namespace HotDog;
public sealed partial class MainWindow : Window
{
    private readonly DispatcherTimer timer = new();
    private bool commanding, stopping;
    private bool? lastTalking;
    private int voiceEpoch, reloadEpoch;
    private JsonNode state = new JsonObject(), status = new JsonObject();
    private string? request;
    private bool voice, polling, modal, closed;
    private long hideAt;
    private static SolidColorBrush Brush(byte r,byte g, byte b) => new(Windows.UI.Color.FromArgb(255,r,g,b));
    private static string S(JsonNode? value) => value?.ToString() ?? "";
    private static bool Yes(JsonNode? value) => value?.GetValue<bool>() == true;
    public MainWindow()
    {
        InitializeComponent();
        AppWindow.Resize(new Windows.Graphics.SizeInt32(1024,800));
        var icon = Path.Combine(AppContext.BaseDirectory,"icon.ico");
        if (File.Exists(icon)) AppWindow.SetIcon(icon);
        Closed += (_,_) => { closed=true; timer.Stop(); Animate(false); logoMotion.Stop(); hotdog_close(); };
        timer.Interval=TimeSpan.FromMilliseconds(250);
        timer.Tick+=(_,_)=>Run(Poll);
    }
    private async void Run(Func<Task> task)
    {
        try { await task(); } catch(Exception e) { if(!closed) Show(e.Message); }
    }
    private void Show(string msg)
    {
        if(Shade.Visibility==Visibility.Visible){PanelStatus(msg,true);return;}
        Notice.Text=msg;
        Toast.Visibility=Visibility.Visible;
        hideAt=Environment.TickCount64+6200;
    }
    private void Ready(object sender,RoutedEventArgs e) => Run(async()=>{
        SetupMotion();
        await Reload();
        if(closed)return;
        timer.Start();
#if PREVIEW
        await CheckPreview();
#endif
        if(!closed && Array.IndexOf(Environment.GetCommandLineArgs(),"--login-voice")>=0 && Yes(state["voice"]?["startVoice"])) await Switch(true);
    });
    private void Layout(object sender,SizeChangedEventArgs e)
    {
        if(e.NewSize.Width!=e.PreviousSize.Width){
            double inset=Math.Clamp(Math.Round(e.NewSize.Width*.028),16,64);
            Dock.Margin=new Thickness(inset,8,inset,26);
            Messages.Padding=new Thickness(inset,28,inset,28);
            foreach(StackPanel line in Messages.Children)
                if(line.Children[line.Children.Count-1] is Border bubble)bubble.MaxWidth=BubbleWidth;
        }
        bool narrow=e.NewSize.Width<910;
        Grid.SetRow(Modes,narrow?1:0);
        Modes.Margin=new Thickness(0,narrow?10:0,0,0);
        bool stacked=e.NewSize.Width<584;
        Identity.Orientation=stacked?Orientation.Vertical:Orientation.Horizontal;
        Identity.Spacing=stacked?2:9;
        foreach(Button action in HeaderActions.Children)
            action.Padding=stacked?new Thickness(8,9,8,9):new Thickness(14,9,14,9);
        ModelBadge.Padding=stacked?new Thickness(6,2,6,2):new Thickness(11,5,11,5);
        Model.MaxWidth=stacked?Math.Clamp(e.NewSize.Width-286,26,70):70;
        NameLabel.FontSize=stacked?17:19;
        MemoryLabel.Visibility=e.NewSize.Width<470?Collapsed:Visibility.Visible;
        NameLabel.MaxWidth=Math.Clamp(e.NewSize.Width-(narrow?502:808),45,150);
        if(stacked)NameLabel.MaxWidth=Math.Clamp(e.NewSize.Width-232,45,150);
        Header.Padding=new Thickness(e.NewSize.Width<480?6:22,12,12,12);
        SizeDog();
    }
    private void SizeDog() => Orbit.Width=Orbit.Height=Math.Clamp(Root.ActualHeight-(voice?392:390),144,voice?312:232);
    private async Task Reload()
    {
        int revision=++reloadEpoch;
        var next=await Call("state");
        if(closed||revision!=reloadEpoch)return;
        state=next;
        NameLabel.Text=S(state["name"]);
        if(skinRevision==0){
            try{await LoadPortrait();}
            catch(Exception ex){Show(ex.Message+"。请在设置中恢复小狗或重新导入形象。");}
        }
        if(closed||revision!=reloadEpoch)return;
        Messages.Children.Clear();
        foreach(var item in state["messages"]!.AsArray()) Bubble(S(item!["text"]),S(item["role"])=="user");
        Draw();
        ScrollToEnd();
        if(Yes(state["keyError"])) Show("原有密钥暂时无法读取，请检查系统账户。");
    }
    private double BubbleWidth {
        get {
            var available=Root.ActualWidth-Messages.Padding.Left-Messages.Padding.Right;
            return Math.Max(144, Math.Min(available-64, Math.Min(available*.78, 960)));
        }
    }
    private void Bubble(string text,bool user)
    {
        var line=new StackPanel { Orientation=Orientation.Horizontal,Spacing=9,HorizontalAlignment=user?HorizontalAlignment.Right:HorizontalAlignment.Left };
        if(!user)line.Children.Add(new Image{Source=Logo.Source,Width=34,Height=34,VerticalAlignment=VerticalAlignment.Top});
        line.Children.Add(new Border {
            CornerRadius=user?new CornerRadius(18,5,18,18):new CornerRadius(5,18,18,18),
            Padding=new Thickness(17,12,17,12),Background=user?Brush(105,89,229):Brush(255,255,255),
            MaxWidth=BubbleWidth,
            Child=new TextBlock {Text=text,FontSize=16,LineHeight=25,TextWrapping=TextWrapping.Wrap,IsTextSelectionEnabled=true,Foreground=user?Brush(255,255,255):Brush(43,43,66)}
        });
        Messages.Children.Add(line);
    }
    private void ScrollToEnd()
    {
        if(voice||Messages.Children.Count==0)return;
        DispatcherQueue.TryEnqueue(()=>{if(!closed){Timeline.UpdateLayout();Timeline.ChangeView(null,Timeline.ScrollableHeight,null,true);}});
    }
    private void Draw()
    {
        bool empty=Messages.Children.Count==0;
        Hero.Visibility=voice||empty?Visibility.Visible:Collapsed;
        Timeline.Visibility=Hero.Visibility==Visibility.Visible?Collapsed:Visibility.Visible;
        Outer.Visibility=CallButton.Visibility=Hint.Visibility=voice?Visibility.Visible:Collapsed;
        Ideas.Visibility=Dock.Visibility=voice?Collapsed:Visibility.Visible;
        foreach(var tab in new[]{TextMode,VoiceMode}){
            bool on=(tab==VoiceMode)==voice;
            tab.Foreground=on?Brush(101,84,223):Brush(103,103,128);
            tab.Background=on?Brush(255,255,255):new SolidColorBrush(Microsoft.UI.Colors.Transparent);
        }
        SizeDog();
        Animate(Hero.Visibility==Visibility.Visible);
        if(!voice){
            TextStatus();
            TitleLabel.Text="嗨，我是"+NameLabel.Text;
            Subtitle.Text="今天想聊点什么？";
            SetPose("neutral",0);
        }else{
            UpdateVoice();
        }
    }
    private string WakeWord
    {
        get{
            var cfg=state["voice"];
            return S(cfg?[S(cfg?["engine"])=="seeduplex"?"seedWord":"wakeWord"]).Trim();
        }
    }
    private bool Talking => Yes(status["active"]);
    private void UpdateVoice()
    {
        bool talking=Talking;
        bool arming=WakeWord!="" && (commanding||Yes(status["waiting"]));
        string title=talking?"对话中":arming?"等待唤醒":"语音对话";
        string subtitle=S(status["phase"]);
        if(Yes(status["armed"]))subtitle=$"说「{WakeWord}」唤醒我";
        if(subtitle=="")subtitle=arming?"正在准备语音":"点击下方按钮开始对话";
        VoiceStatus(arming);
        if(TitleLabel.Text!=title)TitleLabel.Text=title;
        if(Subtitle.Text!=subtitle)Subtitle.Text=subtitle;
        if(lastTalking!=talking){
            MicIcon.Glyph=talking?"\uE71A":"\uE720";
            Hint.Text=talking?"点击结束对话":"点击开始对话";
            CallButton.Background=talking?Brush(222,94,118):Brush(105,89,229);
            lastTalking=talking;
        }
        CallButton.IsEnabled=!Yes(status["starting"]);
        string mood=!talking?"neutral":S(status["phase"]) switch {
            "我在听" or "正在识别"=>"listen","正在思考"=>"thinking",_=>S(status["mood"])};
        SetPose(mood,talking && S(status["phase"])=="正在说话"?status["level"]?.GetValue<int>()??0:0);
    }
    private void SetPollRate()
    {
        var interval=TimeSpan.FromMilliseconds(voice?(Talking?40:110):250);
        if(timer.Interval!=interval)timer.Interval=interval;
    }
    private async Task Poll()
    {
        if(polling||closed||commanding)return;
        polling=true;
        int epoch=voiceEpoch;
        try{
            if(Toast.Visibility==Visibility.Visible && Environment.TickCount64>hideAt)Toast.Visibility=Collapsed;
            var current=await Call("status");
            if(closed||epoch!=voiceEpoch)return;
            status=current;
            if(!Yes(status["running"]))stopping=false;
            if(voice)UpdateVoice();
            SetPollRate();
            // The transcript is hidden during a call. Switch(false) refreshes it once.
            if(!voice && !changing && request==null && Yes(status["dirty"]))await Reload();
            if(current["notice"] is JsonNode n)Show(S(n));
            if(!changing && !modal && current["pending"] is JsonNode p)Run(()=>ConfirmDevice(p));
        }finally{polling=false;}
    }
    private async Task ConfirmDevice(JsonNode p)
    {
        var decision=await Dialog("允许这次操作？",Label(S(p["label"])+"\n仅本次有效，30 秒内未确认将取消。"),"允许");
        await Call("decision",new{id=S(p["id"]),allow=decision});
    }
    private async Task StartVoice(bool direct)
    {
        // A stop is asynchronous. Do not attach to a worker from the previous tab.
        for(int i=0;stopping && i<40;i++){
            if(!Yes((await Call("status"))["running"])){stopping=false;break;}
            await Task.Delay(50);
        }
        if(!closed)status=await Call("start",new{direct});
    }
    private async Task Switch(bool on)
    {
        if(request!=null){Show("请先停止当前回复。");return;}
        if(on==voice||commanding||closed||state["voice"]==null)return;
        ++voiceEpoch;
        commanding=true;
        voice=on;
        status=new JsonObject();
        try{
            Draw();
            if(!on){
                stopping=Yes((await Call("stop"))["running"]);
                await Reload();
            }else if(WakeWord!=""){
                await StartVoice(false);
            }
        }finally{
            commanding=false;
            if(voice)UpdateVoice();
            SetPollRate();
        }
    }
    private void Chat(object sender,RoutedEventArgs e){if(!changing)Run(()=>Switch(false));}
    private void Voice(object sender,RoutedEventArgs e){if(!changing)Run(()=>Switch(true));}
    private void Toggle(object sender,RoutedEventArgs e)=>Run(async()=>{
        if(!voice||changing||commanding||Yes(status["starting"]))return;
        ++voiceEpoch;
        commanding=true;
        try{
            if(Talking)status=await Call("hangup");
            else await StartVoice(true);
        }finally{
            commanding=false;
            UpdateVoice();
            SetPollRate();
        }
    });
    private void Suggest(object sender,RoutedEventArgs e){Entry.Text=(string)((Button)sender).Content; Entry.Focus(FocusState.Programmatic);}
    private void OnKey(object sender,KeyRoutedEventArgs e){if(e.Key==VirtualKey.Enter){e.Handled=true;if(request==null)Send(sender,e);}}
    private void Send(object sender,RoutedEventArgs e)=>Run(SendOrStop);
    private async Task SendOrStop()
    {
        if(changing||commanding||closed||voice||SheetOpen||state["voice"]==null)return;
        if(request is string pending){
            await Call("cancel",new{id=pending});
            if(request==pending)await FinishRequest();
            return;
        }
        string text=Entry.Text.Trim();
        if(text=="")return;
        string id=Guid.NewGuid().ToString("N");
        ++reloadEpoch;
        request=id;
        Entry.Text=""; Arrow.Glyph="\uE71A";
        Bubble(text,true); Bubble("正在思考…",false); Draw();ScrollToEnd();
        var chatEpoch=state["chatEpoch"];
        try{ await Call("chat",new{id,text,chatEpoch}); }
        catch{
            // A stopped request can return after another chat has already begun.
            if(request!=id||closed)return;
            if(Entry.Text=="")Entry.Text=text;
            throw;
        }
        finally{if(request==id && !closed)await FinishRequest();}
    }
    private async Task FinishRequest()
    {
        request=null;
        Arrow.Glyph="\uE74A";
        TextStatus();
        await Reload();
    }
    private static TextBlock Label(string text) => new(){Text=text,TextWrapping=TextWrapping.Wrap,MaxWidth=398};
    private async Task<bool> Dialog(string title,FrameworkElement content,string ok="")
    {
        if(modal)return false;
        modal=true;
        try{
            var scroll=new ScrollViewer{Content=content,MaxHeight=Math.Max(166,Root.ActualHeight-245),Width=Math.Clamp(Root.ActualWidth-125,225,416)};
            var panel=new ContentDialog{XamlRoot=Root.XamlRoot,Title=title,Content=scroll,PrimaryButtonText=ok,CloseButtonText=ok==""?"完成":"取消"};
#if PREVIEW
            previewDialog=panel;
#endif
            try{return await panel.ShowAsync()==ContentDialogResult.Primary;}
            finally{scroll.Content=null;}
        }finally{modal=false;}
    }
}
