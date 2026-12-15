using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Microsoft.UI.Xaml.Input;
using System;
using System.Collections.Generic;
using System.IO;
using System.Text.Json.Nodes;
using System.Threading.Tasks;
using Windows.Storage.Streams;
using Windows.System;
using static HotDog.Core;
using static Microsoft.UI.Xaml.Visibility;

namespace HotDog;
public sealed partial class MainWindow : Window
{
    private readonly DispatcherTimer timer = new();
    private readonly Dictionary<string, BitmapImage> frames = new();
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
        Closed += (_,_) => { closed=true; timer.Stop(); hotdog_close(); };
        timer.Interval=TimeSpan.FromMilliseconds(125);
        timer.Tick+=(_,_)=>Run(Poll);
    }
    private async void Run(Func<Task> task)
    {
        try { await task(); } catch(Exception e) { if(!closed) Show(e.Message); }
    }
    private void Show(string msg)
    {
        Notice.Text=msg;
        Toast.Visibility=Visibility.Visible;
        hideAt=Environment.TickCount64+6200;
    }
    private void Ready(object sender,RoutedEventArgs e) => Run(async()=>{
        await Reload();
        timer.Start();
#if PREVIEW
        await Task.Delay(1100);
        await Snapshot("welcome");
        await Switch(true);
        await Task.Delay(650);
        await Snapshot("voice");
        await Switch(false);
        Settings(Root,new RoutedEventArgs());
        await Task.Delay(850);
        if(!modal)throw new InvalidOperationException("设置未打开");
        File.WriteAllText(Path.Combine(AppContext.BaseDirectory,"settings-ok.txt"),"Settings opened");
        Close();
#endif
        if (Array.IndexOf(Environment.GetCommandLineArgs(),"--login-voice")>=0 && Yes(state["voice"]?["startVoice"])) await Switch(true);
    });
#if PREVIEW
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
#endif
    private void Layout(object sender,SizeChangedEventArgs e)
    {
        bool narrow=e.NewSize.Width<850;
        Grid.SetRow(Modes,narrow?1:0);
        Modes.Margin=new Thickness(0,narrow?10:0,0,0);
        ModelBadge.Visibility=e.NewSize.Width<580?Collapsed:Visibility.Visible;
        MemoryLabel.Visibility=e.NewSize.Width<470?Collapsed:Visibility.Visible;
        NameLabel.MaxWidth=Math.Clamp(e.NewSize.Width-296,45,150);
        Header.Padding=new Thickness(e.NewSize.Width<480?6:22,12,12,12);
        SizeDog();
    }
    private void SizeDog() => Orbit.Width=Orbit.Height=Math.Clamp(Root.ActualHeight-(voice?392:390),144,voice?312:232);
    private async Task<BitmapImage> Frame(string mood="neutral",int open=0)
    {
        string key=mood+open;
        if(frames.TryGetValue(key,out var image)) return image;
        var bytes=Convert.FromBase64String(S((await Call("avatar",new {mood,open}))["png"]));
        using var stream=new InMemoryRandomAccessStream();
        using var writer=new DataWriter(stream);
        writer.WriteBytes(bytes);
        await writer.StoreAsync();
        stream.Seek(0);
        var bmp=new BitmapImage();
        await bmp.SetSourceAsync(stream);
        frames[key]=bmp;
        return bmp;
    }
    private async Task Reload()
    {
        state=await Call("state");
        NameLabel.Text=S(state["name"]);
        string model=S(state["services"]?["chat"]?["model"]);
        Model.Text=model==""?"配置模型":model.Contains("deepseek",StringComparison.OrdinalIgnoreCase)?"DeepSeek":model;
        Logo.Source=await Frame("icon");
        Messages.Children.Clear();
        foreach(var item in state["messages"]!.AsArray()) Bubble(S(item!["text"]),S(item["role"])=="user");
        Draw();
        Dog.Source=await Frame();
        if(Yes(state["keyError"])) Show("原有密钥暂时无法读取，请检查系统账户。");
    }
    private void Bubble(string text,bool user)
    {
        var line=new StackPanel { Orientation=Orientation.Horizontal,Spacing=9,HorizontalAlignment=user?HorizontalAlignment.Right:HorizontalAlignment.Left };
        if(!user)line.Children.Add(new Image{Source=Logo.Source,Width=34,Height=34,VerticalAlignment=VerticalAlignment.Top});
        line.Children.Add(new Border {
            CornerRadius=user?new CornerRadius(18,5,18,18):new CornerRadius(5,18,18,18),
            Padding=new Thickness(17,12,17,12),Background=user?Brush(105,89,229):Brush(255,255,255),
            MaxWidth=Math.Clamp(Root.ActualWidth-126,158,538),
            Child=new TextBlock {Text=text,FontSize=16,LineHeight=25,TextWrapping=TextWrapping.Wrap,IsTextSelectionEnabled=true,Foreground=user?Brush(255,255,255):Brush(43,43,66)}
        });
        Messages.Children.Add(line);
        DispatcherQueue.TryEnqueue(()=>{Timeline.UpdateLayout();Timeline.ChangeView(null,Timeline.ScrollableHeight,null,true);});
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
        if(!voice){
            TitleLabel.Text="嗨，我是"+NameLabel.Text;
            Subtitle.Text="今天想聊点什么？";
        }else{
            bool talking=Yes(status["running"])&&!Yes(status["waiting"]);
            TitleLabel.Text=talking?"对话中":Yes(status["waiting"])?"等待唤醒":"语音对话";
            Subtitle.Text=S(status["phase"]) is {Length:>0} phase?phase:"点击下方按钮，和我说说话";
            MicIcon.Glyph=talking?"\uE71A":"\uE720";
            Hint.Text=talking?"点击结束对话":"点击开始对话";
            CallButton.Background=talking?Brush(222,94,118):Brush(105,89,229);
        }
    }
    private async Task Poll()
    {
        if(polling||closed)return;
        polling=true;
        try{
            long now=Environment.TickCount64;
            if(now>hideAt) Toast.Visibility=Collapsed;
            if(Hero.Visibility==Visibility.Visible)Float.Y=Math.Sin(now/650.0)*3;
            if(voice||request!=null||Yes(status["running"])||now%1000<125){
                status=await Call("status");
                if(Yes(status["dirty"]))await Reload();
                if(status["notice"] is JsonNode n)Show(S(n));
                if(!modal && status["pending"] is JsonNode p){
                    var decision=await Dialog("允许这次操作？",Label(S(p["label"])+"\n仅本次有效，30 秒内未确认将取消。"),"允许");
                    await Call("decision",new{id=S(p["id"]),allow=decision});
                }
                if(voice)Draw();
            }
            if(Hero.Visibility==Visibility.Visible){
                int level=voice?status["level"]?.GetValue<int>()??0:0;
                string mood=voice&&Yes(status["running"])?S(status["mood"]):"neutral";
                Dog.Source=await Frame(now%4650<140?"blink":mood,level>35?2:level>2?1:0);
            }
        }finally{polling=false;}
    }
    private async Task Switch(bool on)
    {
        if(request!=null||on==voice)return;
        voice=on; Draw();
        if(!on){
            status=await Call("stop"); await Reload();
        }else{
            var cfg=state["voice"];
            string word=S(cfg?[S(cfg?["engine"])=="seeduplex"?"seedWord":"wakeWord"]);
            if(word!="")status=await Call("start");
        }
    }
    private void Chat(object sender,RoutedEventArgs e)=>Run(()=>Switch(false));
    private void Voice(object sender,RoutedEventArgs e)=>Run(()=>Switch(true));
    private void Toggle(object sender,RoutedEventArgs e)=>Run(async()=>{
        status=Yes(status["running"])&&!Yes(status["waiting"])?await Call("hangup"):await Call("start",new{direct=true});
        Draw();
    });
    private void Suggest(object sender,RoutedEventArgs e){Entry.Text=(string)((Button)sender).Content; Entry.Focus(FocusState.Programmatic);}
    private void OnKey(object sender,KeyRoutedEventArgs e){if(e.Key==VirtualKey.Enter){e.Handled=true;Send(sender,e);}}
    private void Send(object sender,RoutedEventArgs e)=>Run(async()=>{
        if(request!=null){await Call("cancel",new{id=request});return;}
        string text=Entry.Text.Trim();
        if(text=="")return;
        request=Guid.NewGuid().ToString("N");
        Entry.Text=""; Arrow.Glyph="\uE71A";
        Bubble(text,true); Bubble("正在思考…",false); Draw();
        try{ await Call("chat",new{id=request,text}); }
        catch{ if(Entry.Text=="") Entry.Text=text; throw; }
        finally{request=null;Arrow.Glyph="\uE74A";await Reload();}
    });
    private void NewChat(object sender,RoutedEventArgs e)=>Run(async()=>{await Call("chat-new");await Switch(false);await Reload();});
    private static TextBlock Label(string text) => new(){Text=text,TextWrapping=TextWrapping.Wrap,MaxWidth=398};
    private async Task<bool> Dialog(string title,FrameworkElement content,string ok="")
    {
        if(modal)return false;
        modal=true;
        try{
            var scroll=new ScrollViewer{Content=content,MaxHeight=Math.Max(166,Root.ActualHeight-245),Width=Math.Clamp(Root.ActualWidth-125,225,416)};
            var panel=new ContentDialog{XamlRoot=Root.XamlRoot,Title=title,Content=scroll,PrimaryButtonText=ok,CloseButtonText=ok==""?"完成":"取消"};
            try{return await panel.ShowAsync()==ContentDialogResult.Primary;}
            finally{scroll.Content=null;}
        }finally{modal=false;}
    }
    private void History(object sender,RoutedEventArgs e)=>Run(async()=>{
        var list=new ListView();
        var items=(await Call("chats")).AsArray();
        foreach(var c in items)list.Items.Add(S(c!["title"]));
        if(items.Count==0){Show("还没有历史聊天，新建聊天后可以在这里找回上一段。");return;}
        if(await Dialog("历史聊天",list,"打开")&&list.SelectedIndex>=0){
            await Call("chat-open",new{id=S(items[list.SelectedIndex]!["id"])});await Switch(false);await Reload();
        }
    });
    private void Memory(object sender,RoutedEventArgs e)=>Run(async()=>{
        var sync=await Call("memory-sync");
        if(Yes(sync["conflict"])){
            var preview=await Call("memory-preview");
            if(await Dialog("用文件内容替换现有记忆？",Label(S(preview["edited"])),"替换"))await Call("memory-apply",preview);
        }
        await Reload();
        var panel=new StackPanel{Spacing=12};
        var open=new Button{Content="在记事本中编辑"};
        var info=Label("");
        open.Click+=(_,_)=>Run(async()=>{
            var r=await Call("memory-open");
            info.Text=Yes(r["conflict"])?"文件已有改动，请重新打开记忆核对。":"编辑并保存后，点完成即可同步。";
        });
        panel.Children.Add(open);panel.Children.Add(info);
        foreach(var note in state["memories"]!.AsArray()){
            string old=S(note);
            var box=new TextBox{Text=old,TextWrapping=TextWrapping.Wrap,MaxLength=240};
            var save=new Button{Content="保存"};
            var del=new Button{Content="删除"};
            save.Click+=(_,_)=>Run(async()=>{string text=box.Text; await Call("memory-edit",new{old,text}); old=text.Trim(); info.Text="已保存";});
            del.Click+=(_,_)=>Run(async()=>{await Call("forget",new{text=old});box.Visibility=save.Visibility=del.Visibility=Collapsed;});
            panel.Children.Add(new Grid{ColumnDefinitions={new ColumnDefinition(),new ColumnDefinition{Width=GridLength.Auto},new ColumnDefinition{Width=GridLength.Auto}},ColumnSpacing=5,Children={box,save,del}});
            Grid.SetColumn(save,1);Grid.SetColumn(del,2);
        }
        var add=new TextBox{PlaceholderText="添加一条记忆", MaxLength=240};panel.Children.Add(add);
        if(await Dialog("记忆",panel,"完成")&&add.Text.Trim()!="")await Call("remember",new{text=add.Text});
        if(Yes((await Call("memory-sync"))["conflict"])) Show("记忆文件已更改，重新打开记忆进行核对。");
        await Reload();
    });
    private void Settings(object sender,RoutedEventArgs e)=>Run(async()=>{
        var fields=(await Call("fields")).AsArray();
        var inputs=new Dictionary<string,Func<string>>();
        var controls=new Dictionary<string,TextBox>();
        var remove=new Dictionary<string,bool>();
        var panel=new StackPanel{Spacing=12};
        var skin=new Button{Content="导入形象包"};
        var reset=new Button{Content="恢复小狗"};
        var feedback=Label("选择含 character.json、body.svg 和 icon.svg 的文件夹");
        async Task Skin(string? path){
            try{await Call(path==null?"reset":"import",new{path});frames.Clear();await Reload();feedback.Text="已更新形象";}
            catch(Exception ex){feedback.Text=ex.Message;}
        }
        skin.Click+=(_,_)=>Run(async()=>{
            var picker=new Windows.Storage.Pickers.FolderPicker();
            WinRT.Interop.InitializeWithWindow.Initialize(picker,WinRT.Interop.WindowNative.GetWindowHandle(this));
            picker.FileTypeFilter.Add("*");
            var folder=await picker.PickSingleFolderAsync(); if(folder!=null)await Skin(folder.Path);
        });
        reset.Click+=(_,_)=>Run(()=>Skin(null));
        panel.Children.Add(new StackPanel{Orientation=Orientation.Horizontal,Spacing=8,Children={skin,reset}});
        panel.Children.Add(feedback);
        foreach(var node in fields){
            var f=node!;string k=S(f["id"]),title=S(f["label"]),value=S(f["value"]);
            if(k=="services.chat.url"||k=="services.asr.url"){
                bool chat=k=="services.chat.url";
                var preset=new Button{Content=chat?"填入 DeepSeek 地址和模型":"填入硅基流动 ASR / TTS 预设"};
                preset.Click+=(_,_)=>{
                    foreach(var row in fields){
                        string fieldId=S(row!["id"]);
                        if(row["preset"]!=null && fieldId.StartsWith("services.chat.")==chat)controls[fieldId].Text=S(row["preset"]);
                    }
                };
                panel.Children.Add(preset);
            }
            switch(S(f["kind"])){
            case "secret":
                var password=new PasswordBox{Header=title,PlaceholderText=Yes(f["saved"])?"已保存，留空保留":"输入密钥"};
                inputs[k]=()=>password.Password;panel.Children.Add(password);
                if(Yes(f["saved"])){
                    var clear=new CheckBox{Content="移除此密钥"};
                    clear.Click+=(_,_)=>remove[k.Split('.')[1]]=clear.IsChecked==true;
                    panel.Children.Add(clear);
                }
                break;
            case "bool":
                var box=new CheckBox{Content=title,IsChecked=value=="true"};
                inputs[k]=()=>box.IsChecked==true?"true":"false";panel.Children.Add(box);break;
            case "select":
                var combo=new ComboBox{Header=title,HorizontalAlignment=HorizontalAlignment.Stretch};
                foreach(var option in f["options"]!.AsArray()){
                    combo.Items.Add(new ComboBoxItem{Content=S(option![1]),Tag=S(option[0])});
                    if(S(option[0])==value)combo.SelectedIndex=combo.Items.Count-1;
                }
                inputs[k]=()=>SItem(combo);panel.Children.Add(combo);break;
            default:
                var field=new TextBox{Header=title,Text=value,AcceptsReturn=k=="persona",TextWrapping=TextWrapping.Wrap};
                controls[k]=field;inputs[k]=()=>field.Text;panel.Children.Add(field);break;
            }
        }
        var power=(await Call("ping"))["power"];
        panel.Children.Add(Label(power==null?"热狗 7.1   ·   暂无电源数据":$"{power["currentMa"]} mA   ·   {power["powerMw"]} mW"));
        while(await Dialog("设置",panel,"保存")){
            var data=new JsonObject();
            foreach(var pair in inputs)data[pair.Key]=pair.Value();
            var keys=new JsonObject();foreach(var pair in remove)keys[pair.Key]=pair.Value;data["removeKeys"]=keys;
            try{await Call("save",data);}
            catch(Exception ex){await Dialog("未保存",Label(ex.Message));continue;}
            await Switch(false);await Reload();Show("已保存设置");break;
        }
    });
    private static string SItem(ComboBox c)=>(string)((ComboBoxItem)c.SelectedItem).Tag;
}
