using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using System;
using System.Collections.Generic;
using System.Text.Json.Nodes;
using System.Threading.Tasks;
using static HotDog.Core;

namespace HotDog;

public sealed partial class MainWindow
{
    private void Settings(object sender,RoutedEventArgs e)=>Run(()=>Change(OpenSettings));

    private async Task OpenSettings()
    {
        if(request!=null){Show("请等待回复完成或先停止回复。");return;}
        var fields=(await Call("fields")).AsArray();
        var power=(await Call("ping"))["power"];
        var inputs=new Dictionary<string,Func<string>>();
        var controls=new Dictionary<string,TextBox>();
        var remove=new Dictionary<string,bool>();
        OpenPanel("设置","热狗 8.1.0  ·  个性与服务","\uE713");
        var titles=new[]{"角色","语音","文字","声纹"};
        var pages=new StackPanel[titles.Length];
        var tabs=new Button[titles.Length];
        void Select(int index)
        {
            for(int i=0;i<pages.Length;i++){
                pages[i].Visibility=i==index?Visibility.Visible:Visibility.Collapsed;
                tabs[i].Foreground=i==index?Accent:Brush(105,103,134);
                tabs[i].Background=i==index?Brush(236,233,255):Brush(248,248,252);
            }
            PageScroll.ChangeView(null,0,null,true);
            PanelStatus(index switch {
                0 when power!=null => $"{power["currentMa"]} mA   ·   {power["powerMw"]} mW",
                0 => "形象导入后立即生效。",
                3 => "声纹修改在保存后生效。",
                _ => "接口地址不变时，密钥留空可保留原值。"
            });
        }
        PageTabs.Visibility=Visibility.Visible;
        for(int i=0;i<pages.Length;i++){
            int index=i;
            var tab=new Button {Content=titles[i],FontSize=14,Padding=new Thickness(2,10,2,10),
                CornerRadius=new CornerRadius(12),HorizontalAlignment=HorizontalAlignment.Stretch};
            tab.Click+=(_,_)=>Select(index);
            PageTabs.ColumnDefinitions.Add(new ColumnDefinition());
            Grid.SetColumn(tab,i);
            PageTabs.Children.Add(tab);
            tabs[i]=tab;
            pages[i]=new StackPanel {Spacing=14};
            PageContent.Children.Add(pages[i]);
        }
        AddSkin(pages[0]);
        var identity=Card(pages[0],"角色信息");
        var engine=Card(pages[1],"对话方式");
        var seed=Card(pages[1],"豆包实时语音");
        var seedCard=pages[1].Children[pages[1].Children.Count-1];
        var chat=Card(pages[2],"文字模型");
        var classicGroup=new StackPanel {Spacing=14};
        pages[1].Children.Add(classicGroup);
        var asr=Card(classicGroup,"语音识别");
        var fileAsr=new StackPanel {Spacing=12};
        var streamAsr=new StackPanel {Spacing=12};
        var tts=Card(classicGroup,"语音合成");
        var classic=Card(classicGroup,"唤醒与收音");
        void SelectMode(bool duplex){
            seedCard.Visibility=duplex?Visibility.Visible:Visibility.Collapsed;
            classicGroup.Visibility=duplex?Visibility.Collapsed:Visibility.Visible;
        }
        Func<string?> speakerUpdate=()=>null;
        void SelectAsr(bool streaming)
        {
            fileAsr.Visibility=streaming?Visibility.Collapsed:Visibility.Visible;
            streamAsr.Visibility=streaming?Visibility.Visible:Visibility.Collapsed;
            if(remove.TryGetValue(streaming?"doubaoAsr":"asr",out bool pending) && pending)
                PanelStatus(streaming?"保存后移除豆包流式识别密钥。":"保存后移除普通语音识别密钥。");
            else if(remove.TryGetValue(streaming?"asr":"doubaoAsr",out bool hidden) && hidden)
                PanelStatus("已切换识别方式，之前选中的密钥不会移除。");
        }
        void Preset(StackPanel parent,string service,string title)
        {
            parent.Children.Add(ActionButton(title,()=>{
                foreach(var row in fields){
                    string key=S(row!["id"]);
                    if(row["preset"]!=null && key.StartsWith($"services.{service}."))
                        controls[key].Text=S(row["preset"]);
                }
                PanelStatus("已填入预设，保存后生效。");
                return Task.CompletedTask;
            }));
        }
        chat.Children.Add(Caption("文字聊天和经典语音共用这个模型。"));
        fileAsr.Children.Add(Caption("停顿后上传录音片段，支持 OpenAI 兼容接口。"));
        streamAsr.Children.Add(Caption("豆包只负责实时转写。请填写流式语音识别 2.0（小时版）的 API Key。"));
        Preset(chat,"chat","填入 DeepSeek 预设");
        Preset(fileAsr,"asr","填入硅基流动识别预设");
        Preset(tts,"tts","填入硅基流动合成预设");
        foreach(var node in fields){
            var f=node!;
            string k=S(f["id"]),title=S(f["label"]),value=S(f["value"]);
            if(k=="voice.speakerFilter"){
                speakerUpdate=AddSpeaker(pages[3],f,inputs);
                continue;
            }
            int dot=title.IndexOf(" · ",StringComparison.Ordinal);
            if(dot>=0)title=title[(dot+3)..];
            var panel=k switch {
                "name" or "persona" or "expressive"=>identity,
                "voice.engine" or "voice.waitSeconds"=>engine,
                "services.seeduplex.key" or "voice.seedVoice" or "voice.seedWord" or "voice.startVoice"=>seed,
                _ when k.StartsWith("services.chat.")=>chat,
                "voice.asrProvider"=>asr,
                "services.doubaoAsr.key"=>streamAsr,
                _ when k.StartsWith("services.asr.")=>fileAsr,
                _ when k.StartsWith("services.tts.")=>tts,
                _=>classic
            };
            switch(S(f["kind"])){
            case "secret":
                var password=new PasswordBox{Header=title,CornerRadius=new CornerRadius(10),
                    PlaceholderText=Yes(f["saved"])?"已保存，留空保留":"输入 API Key"};
                var provider=k.Split('.')[1];
                inputs[k]=()=>password.IsEnabled?password.Password:"";
                if(Yes(f["saved"])){
                    var button=new Button{Padding=new Thickness(12,9,12,9),CornerRadius=new CornerRadius(11),
                        VerticalAlignment=VerticalAlignment.Bottom};
                    void MarkRemoval(bool pending){
                        remove[provider]=pending;
                        password.IsEnabled=!pending;
                        password.PlaceholderText=pending?"保存时移除":"已保存，留空保留";
                        button.Content=pending?"撤销移除":"移除密钥";
                        button.Foreground=pending?Accent:Brush(189,55,83);
                        button.Background=pending?Brush(239,236,255):Brush(255,241,244);
                    }
                    MarkRemoval(false);
                    button.Click+=(_,_)=>{
                        MarkRemoval(!remove[provider]);
                        PanelStatus(remove[provider]?"保存设置后移除此密钥，取消可放弃修改。":"已撤销移除。");
                    };
                    panel.Children.Add(Row(password,button));
                }else panel.Children.Add(password);
                break;
            case "bool":
                var box=new ToggleSwitch{IsOn=value=="true",OnContent="",OffContent="",MinWidth=46,Width=54};
                Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(box,title);
                var label=Label(title);label.VerticalAlignment=VerticalAlignment.Center;
                inputs[k]=()=>box.IsOn?"true":"false";
                panel.Children.Add(Row(label,box));break;
            case "select":
                var combo=new ComboBox{Header=title,CornerRadius=new CornerRadius(10),HorizontalAlignment=HorizontalAlignment.Stretch};
                foreach(var option in f["options"]!.AsArray()){
                    combo.Items.Add(new ComboBoxItem{Content=S(option![1]),Tag=S(option[0])});
                    if(S(option[0])==value)combo.SelectedIndex=combo.Items.Count-1;
                }
                inputs[k]=()=>combo.SelectedItem is ComboBoxItem item?(string)item.Tag:value;
                if(k=="voice.asrProvider")
                    combo.SelectionChanged+=(_,_)=>SelectAsr(inputs[k]()=="doubao");
                if(k=="voice.engine")
                    combo.SelectionChanged+=(_,_)=>SelectMode(inputs[k]()=="seeduplex");
                panel.Children.Add(combo);break;
            default:
                var field=new TextBox{Header=title,Text=value,AcceptsReturn=k=="persona",
                    MinHeight=k=="persona"?78:36,CornerRadius=new CornerRadius(10),TextWrapping=TextWrapping.Wrap};
                controls[k]=field;inputs[k]=()=>field.Text;
                panel.Children.Add(field);break;
            }
        }
        seed.Children.Insert(1,Caption("豆包负责识别、对话和合成。切回经典模式可单独配置识别和合成。"));
        SelectMode(inputs["voice.engine"]()=="seeduplex");
        bool Streaming() => inputs.TryGetValue("voice.asrProvider",out var read) && read()=="doubao";
        SelectAsr(Streaming());
        asr.Children.Add(fileAsr);
        asr.Children.Add(streamAsr);
        asr.Children.Add(Caption("只保存当前识别方式的修改，另一组配置和密钥保持不变。"));
        Select(0);
        PageActions.Children.Add(ActionButton("取消",()=>{HidePanel();return Task.CompletedTask;}));
        PageActions.Children.Add(ActionButton("保存设置",async()=>{
            var data=new JsonObject();var keys=new JsonObject();
            if(speakerUpdate() is string update)data["speakerProfile"]=update;
            string inactive=Streaming()?"asr":"doubaoAsr";
            bool replaces=false;
            foreach(var pair in inputs){
                if(pair.Key.StartsWith($"services.{inactive}."))continue;
                string value=pair.Value();
                data[pair.Key]=value;
                replaces|=pair.Key.EndsWith(".key")&&value.Trim()!="";
            }
            foreach(var pair in remove){
                if(pair.Key==inactive)continue;
                keys[pair.Key]=pair.Value;
                replaces|=pair.Value;
            }
            data["removeKeys"]=keys;
            var affected=new List<string>();
            foreach(var (provider,label) in new[]{("chat","文字模型"),("asr","普通语音识别"),("doubaoAsr","豆包流式识别"),
                                                 ("tts","语音合成"),("seeduplex","豆包实时语音")}){
                if(provider==inactive || !remove.TryGetValue(provider,out bool marked))continue;
                var prefix="services."+provider;
                bool changed=controls.ContainsKey(prefix+".url") &&
                    S(data[prefix+".url"]).Trim()!=S(state["services"]?[provider]?["url"]) &&
                    S(data[prefix+".key"]).Trim()=="";
                if(marked || changed)affected.Add(label);
            }
            if(affected.Count!=0 && !await Dialog("确认移除密钥？",
                Label(string.Join("、",affected)+" 的密钥将被移除。更换接口地址时不会自动转移旧密钥。"),"移除并保存"))return;
            if(Yes(state["keyError"]) && replaces){
                if(!await Dialog("替换无法读取的密钥？",Label("系统无法解密原记录。继续将替换本机整份密钥记录，未重新填写的旧密钥将丢失。"),"替换"))return;
                data["replaceUnreadableKeys"]=true;
            }
            await Call("save",data);
            HidePanel();
            if(voice)await Switch(false);else await Reload();
            Show("设置已保存");
        },true));
    }

    private void AddSkin(StackPanel page)
    {
        var panel=Card(page);
        var portrait=new Image {Source=Logo.Source,Width=60,Height=60};
        var info=new StackPanel {Spacing=4,VerticalAlignment=VerticalAlignment.Center};
        info.Children.Add(new TextBlock {Text="应用内形象",FontSize=16,FontWeight=Microsoft.UI.Text.FontWeights.SemiBold});
        info.Children.Add(Caption("选择包含角色配置和两张 SVG 的文件夹。更换立即生效。"));
        panel.Children.Add(Row(info,portrait));
        async Task Update(string? path)
        {
            await Call(path==null?"reset":"import",new{path});
            await LoadPortrait();portrait.Source=Logo.Source;
            await Reload();PanelStatus("形象已更新。");
        }
        var import=ActionButton("导入形象包",async()=>{
            var picker=new Windows.Storage.Pickers.FolderPicker();
            WinRT.Interop.InitializeWithWindow.Initialize(picker,WinRT.Interop.WindowNative.GetWindowHandle(this));
            picker.FileTypeFilter.Add("*");
            var folder=await picker.PickSingleFolderAsync();
            if(folder!=null)await Update(folder.Path);
        });
        panel.Children.Add(new StackPanel {Orientation=Orientation.Horizontal,Spacing=8,
            Children={import,ActionButton("恢复小狗",()=>Update(null))}});
    }
}
