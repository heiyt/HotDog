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
        var inputs=new Dictionary<string,Func<string>>();
        var controls=new Dictionary<string,TextBox>();
        var remove=new Dictionary<string,bool>();
        OpenPanel("设置","热狗 8.0.1  ·  个性与服务","\uE713");
        var pages=new StackPanel[4];
        var tabs=new Button[4];
        var titles=new[]{"角色","语音","文字模型","经典语音"};
        void Select(int index)
        {
            for(int i=0;i<pages.Length;i++){
                pages[i].Visibility=i==index?Visibility.Visible:Visibility.Collapsed;
                tabs[i].Foreground=i==index?Accent:Brush(105,103,134);
                tabs[i].Background=i==index?Brush(236,233,255):Brush(248,248,252);
            }
            PageScroll.ChangeView(null,0,null,true);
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
        var identity=Card(pages[0],"关于我");
        var engine=Card(pages[1],"对话方式");
        var seed=Card(pages[1],"豆包实时语音");
        var chat=Card(pages[2],"文字对话");
        var classic=Card(pages[3],"听说习惯");
        var asr=Card(pages[3],"语音识别");
        var tts=Card(pages[3],"语音合成");
        void Preset(StackPanel parent,bool model)
        {
            parent.Children.Add(ActionButton(model?"填入 DeepSeek 预设":"填入硅基流动识别和合成预设",()=>{
                foreach(var row in fields){
                    string key=S(row!["id"]);
                    if(row["preset"]!=null && key.StartsWith("services.chat.")==model)
                        controls[key].Text=S(row["preset"]);
                }
                PanelStatus("已填入预设，保存后生效。");
                return Task.CompletedTask;
            }));
        }
        Preset(chat,true);Preset(asr,false);
        foreach(var node in fields){
            var f=node!;
            string k=S(f["id"]),title=S(f["label"]),value=S(f["value"]);
            int dot=title.IndexOf(" · ",StringComparison.Ordinal);
            if(dot>=0)title=title[(dot+3)..];
            var panel=k switch {
                "name" or "persona" or "expressive"=>identity,
                "voice.engine" or "voice.waitSeconds"=>engine,
                "services.seeduplex.key" or "voice.seedVoice" or "voice.seedWord" or "voice.startVoice"=>seed,
                _ when k.StartsWith("services.chat.")=>chat,
                _ when k.StartsWith("services.asr.")=>asr,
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
                panel.Children.Add(combo);break;
            default:
                var field=new TextBox{Header=title,Text=value,AcceptsReturn=k=="persona",
                    MinHeight=k=="persona"?78:36,CornerRadius=new CornerRadius(10),TextWrapping=TextWrapping.Wrap};
                controls[k]=field;inputs[k]=()=>field.Text;
                panel.Children.Add(field);break;
            }
        }
        Select(0);
        var power=(await Call("ping"))["power"];
        PanelStatus(power==null?"接口地址不变时，密钥留空可保留原值。":$"{power["currentMa"]} mA   ·   {power["powerMw"]} mW");
        PageActions.Children.Add(ActionButton("取消",()=>{HidePanel();return Task.CompletedTask;}));
        PageActions.Children.Add(ActionButton("保存设置",async()=>{
            var data=new JsonObject();var keys=new JsonObject();
            bool replaces=false;
            foreach(var pair in inputs){
                string value=pair.Value();
                data[pair.Key]=value;
                replaces|=pair.Key.EndsWith(".key")&&value.Trim()!="";
            }
            foreach(var pair in remove){keys[pair.Key]=pair.Value;replaces|=pair.Value;}
            data["removeKeys"]=keys;
            var affected=new List<string>();
            foreach(var (provider,label) in new[]{("chat","文字模型"),("asr","语音识别"),("tts","语音合成"),("seeduplex","豆包")}){
                if(!remove.TryGetValue(provider,out bool marked))continue;
                var prefix="services."+provider;
                bool changed=provider!="seeduplex" &&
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
