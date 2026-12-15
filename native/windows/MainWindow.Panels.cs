using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using System;
using System.Text;
using System.Text.Json.Nodes;
using System.Threading.Tasks;
using Windows.System;
using static HotDog.Core;

namespace HotDog;

public sealed partial class MainWindow
{
    private bool changing, memoryPage;
    private bool SheetOpen => Shade.Visibility==Visibility.Visible;
    private static SolidColorBrush Accent => Brush(105,89,229);
    private static TextBlock Caption(string text,double size=13) => new() {
        Text=text,FontSize=size,Foreground=Brush(111,109,139),TextWrapping=TextWrapping.Wrap
    };
    private static StackPanel Card(StackPanel parent,string title="")
    {
        var content=new StackPanel {Spacing=12};
        if(title!="")content.Children.Add(new TextBlock {Text=title,FontSize=16,FontWeight=Microsoft.UI.Text.FontWeights.SemiBold});
        parent.Children.Add(new Border {Background=Brush(255,255,255),CornerRadius=new CornerRadius(18),
            Padding=new Thickness(18,16,18,16),Child=content});
        return content;
    }
    // The first column can wrap. Trailing actions retain their hit areas.
    private static Grid Row(FrameworkElement lead,params FrameworkElement[] actions)
    {
        var grid=new Grid {ColumnSpacing=6};
        grid.ColumnDefinitions.Add(new ColumnDefinition());
        grid.Children.Add(lead);
        foreach(var action in actions){
            Grid.SetColumn(action,grid.ColumnDefinitions.Count);
            grid.ColumnDefinitions.Add(new ColumnDefinition{Width=GridLength.Auto});
            grid.Children.Add(action);
        }
        return grid;
    }
    private async Task Change(Func<Task> work)
    {
        if(changing||commanding||modal||closed)return;
        changing=true;
        try{await work();}
        finally{changing=false;}
    }
    private Button ActionButton(string text,Func<Task> work,bool primary=false)
    {
        var button=new Button {Content=text,Padding=new Thickness(15,10,15,10),CornerRadius=new CornerRadius(13),
            Foreground=primary?Brush(255,255,255):Accent,Background=primary?Accent:Brush(241,239,255)};
        button.Click+=(_,_)=>Run(()=>Change(work));
        return button;
    }
    private Button IconButton(string glyph,string label,Func<Task> work,bool danger=false)
    {
        var button=ActionButton(label,work);
        button.Content=new FontIcon {Glyph=glyph,FontSize=15};
        button.Padding=new Thickness(11);
        ToolTipService.SetToolTip(button,label);
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetName(button,label);
        if(danger){
            button.Foreground=Brush(198,65,90);
            button.Background=Brush(255,241,244);
        }
        return button;
    }
    private void PanelStatus(string text,bool error=false)
    {
        PageMessage.Text=text;
        PageMessage.Foreground=error?Brush(181,54,81):Brush(111,109,139);
        ToolTipService.SetToolTip(PageMessage,text);
    }
    private void OpenPanel(string title,string description,string glyph)
    {
        if(closed)return;
        memoryPage=false;
        Sheet.VerticalAlignment=title=="设置"?VerticalAlignment.Stretch:VerticalAlignment.Center;
        PageTitle.Text=title;PageNote.Text=description;PageIcon.Glyph=glyph;
        PageContent.Children.Clear();PageActions.Children.Clear();
        PageTabs.Children.Clear();PageTabs.ColumnDefinitions.Clear();
        PageTabs.Visibility=Visibility.Collapsed;
        PageScroll.ChangeView(null,0,null,true);
        PanelStatus("");
        Toast.Visibility=Visibility.Collapsed;
        Main.IsEnabled=false;
        Shade.Visibility=Visibility.Visible;
        Dismiss.Focus(FocusState.Pointer);
    }
    private void HidePanel()
    {
        memoryPage=false;
        Shade.Visibility=Visibility.Collapsed;
        Main.IsEnabled=true;
        PageContent.Children.Clear();PageTabs.Children.Clear();PageActions.Children.Clear();
        if(voice)CallButton.Focus(FocusState.Programmatic);
        else Entry.Focus(FocusState.Programmatic);
    }
    private void PanelKey(object sender,KeyRoutedEventArgs e)
    {
        if(e.Key==VirtualKey.Escape){e.Handled=true;DismissPanel();}
    }
    private void ClosePanel(object sender,RoutedEventArgs e)=>DismissPanel();
    private void DismissPanel()=>Run(()=>Change(FinishPanel));
    private async Task FinishPanel()
    {
        bool sync=memoryPage;
        HidePanel();
        if(sync){
            try{
                if(Yes((await Call("memory-sync"))["conflict"]))Show("记忆文件已更改，请重新打开记忆核对。");
            }finally{await Reload();}
        }
    }

    private void NewChat(object sender,RoutedEventArgs e)=>Run(()=>Change(()=>SelectChat("chat-new")));
    private void History(object sender,RoutedEventArgs e)=>Run(()=>Change(OpenHistory));
    private async Task SelectChat(string route,string? id=null,JsonNode? chatEpoch=null)
    {
        if(request!=null){Show("请先停止当前回复。");return;}
        if(route!="clear" && Talking &&
            !await Dialog(route=="chat-new"?"新建聊天？":"切换聊天？",Label("这会结束当前语音对话，已有消息会保留在历史中。"),"继续"))return;
        ++voiceEpoch;
        await Call(route,new{id,chatEpoch});
        if(SheetOpen)HidePanel();
        voice=false;stopping=false;status=new JsonObject();
        SetPollRate();
        await Reload();
        if(route=="clear")Show("已删除当前聊天，记忆已保留。");
    }
    private async Task OpenHistory()
    {
        var saved=(await Call("chats")).AsArray();
        if(request==null)await Reload();
        OpenPanel("聊天记录","切换对话，或从空白聊天开始。","\uE81C");
        var messages=state["messages"]!.AsArray();
        var current=Card(PageContent,"当前聊天");
        if(messages.Count==0)current.Children.Add(Caption("还没有消息，发送第一条消息后将自动保存。"));
        else current.Children.Add(ChatRow(S(state["chatTitle"]??messages[0]!["text"]),messages[messages.Count-1]!["at"],null));
        var archive=Card(PageContent,"历史聊天  ·  "+saved.Count);
        if(saved.Count==0)archive.Children.Add(Caption("新建聊天后，之前的对话会出现在这里。"));
        foreach(var item in saved)archive.Children.Add(ChatRow(S(item!["title"]),item["at"],S(item["id"])));
        PageActions.Children.Add(ActionButton("＋  新建聊天",()=>SelectChat("chat-new"),true));
        PanelStatus("删除聊天会保留独立记忆。");
    }
    private Grid ChatRow(string title,JsonNode? date,string? id)
    {
        var displayedEpoch=state["chatEpoch"];
        string time="";
        if(long.TryParse(S(date),out long ms) && ms>=0 && ms<=253402300799999)
            time=DateTimeOffset.FromUnixTimeMilliseconds(ms).ToLocalTime().ToString("yyyy-MM-dd   HH:mm");
        var label=new StackPanel {Spacing=4,VerticalAlignment=VerticalAlignment.Center};
        label.Children.Add(new TextBlock{Text=title,TextWrapping=TextWrapping.Wrap,MaxLines=2,TextTrimming=TextTrimming.CharacterEllipsis,FontSize=15});
        if(time!="")label.Children.Add(Caption(time,12));
        var del=IconButton("\uE74D","删除聊天",async()=>{
            string subject=title.Length>64?title[..64]+"…":title;
            if(!await Dialog(id==null?"删除当前聊天？":"删除这段聊天？",
                Label("「"+subject+"」\n\n删除后无法恢复，其他聊天和记忆会保留。"+(id==null && Talking?"当前通话将结束。":"")),"删除"))return;
            if(id==null)await SelectChat("clear",chatEpoch:displayedEpoch);
            else{await Call("chat-delete",new{id});await OpenHistory();PanelStatus("已删除这段聊天。");}
        },true);
        if(id==null)return Row(label,del);
        var rename=IconButton("\uE70F","重命名",()=>RenameChat(id,title));
        return Row(label,ActionButton("打开",()=>SelectChat("chat-open",id)),rename,del);
    }

    private async Task RenameChat(string id,string title)
    {
        var input=new TextBox { Text=title.ReplaceLineEndings(" "), PlaceholderText="聊天标题",
            Header="最多 48 个字符", CornerRadius=new CornerRadius(10) };
        var error=Caption("");
        error.Foreground=Brush(181,54,81);
        var form=new StackPanel { Spacing=8, Children={input,error} };
        input.Loaded+=(_,_)=>{input.Focus(FocusState.Programmatic);input.SelectAll();};
        while(await Dialog("重命名聊天",form,"保存")){
            var text=input.Text.Trim();
            int count=0;
            foreach(var rune in text.EnumerateRunes())count++;
            if(count is 0 or >48){
                error.Text="请填写 1 到 48 个字符的标题。";
                continue;
            }
            if(text==title)return;
            await Call("chat-rename",new{id,title=text});
            await OpenHistory();
            PanelStatus("标题已更新。");
            return;
        }
    }
    private void Memory(object sender,RoutedEventArgs e)=>Run(()=>Change(OpenMemory));
    private async Task OpenMemory()
    {
        if(request!=null){Show("请等待回复完成或先停止回复。");return;}
        string? warning=null;
        try{
            if(Yes((await Call("memory-sync"))["conflict"])){
                var preview=await Call("memory-preview");
                var compare=new StackPanel {Spacing=8};
                foreach(var key in new[]{"current","edited"}){
                    compare.Children.Add(Caption(key=="current"?"应用中的记忆":"文件中的记忆"));
                    foreach(var item in preview[key]!.AsArray())compare.Children.Add(Label(S(item)));
                }
                if(await Dialog("用文件中的记忆替换？",compare,"替换"))await Call("memory-apply",preview);
                else warning="未合并文件修改。可在记事本中继续编辑。";
            }
        }catch(Exception error){warning=error.Message;}
        await Reload();
        OpenPanel("记忆","这里的内容可以在不同聊天间保留。","\uE82D");
        memoryPage=true;
        var add=Card(PageContent,"添加记忆");
        var entry=new TextBox {PlaceholderText="例如，我喜欢喝冰美式",MaxLength=240,CornerRadius=new CornerRadius(10)};
        var notes=Card(PageContent);
        var count=new TextBlock {FontSize=16,FontWeight=Microsoft.UI.Text.FontWeights.SemiBold};
        notes.Children.Add(count);
        void UpdateCount()=>count.Text="已记住  ·  "+(notes.Children.Count-1);
        void AddNote(string old)
        {
            var box=new TextBox {Text=old,TextWrapping=TextWrapping.Wrap,MaxLength=240,CornerRadius=new CornerRadius(10)};
            var save=IconButton("\uE74E","保存修改",async()=>{
                var text=box.Text.Trim();
                await Call("memory-edit",new{old,text});old=text;box.Text=text;PanelStatus("修改已保存");
            });
            Grid? row=null;
            var del=IconButton("\uE74D","删除记忆",async()=>{
                if(!await Dialog("删除这条记忆？",Label(old),"删除"))return;
                await Call("forget",new{text=old});
                notes.Children.Remove(row!);UpdateCount();PanelStatus("已删除这条记忆。");
            },true);
            row=Row(box,save,del);
            notes.Children.Add(row);
        }
        foreach(var note in state["memories"]!.AsArray())AddNote(S(note));
        UpdateCount();
        add.Children.Add(Row(entry,ActionButton("添加",async()=>{
            string text=entry.Text.Trim();
            var result=await Call("remember",new{text});
            if(result["memories"]!.AsArray().Count>=notes.Children.Count)AddNote(text);
            entry.Text="";UpdateCount();PanelStatus("已记住");
        },true)));
        PageActions.Children.Add(ActionButton("用记事本编辑",async()=>{
            var r=await Call("memory-open");
            if(Yes(r["conflict"])){
                if(!await Dialog("继续编辑已有文件？",Label("文件与应用中的记忆不同。继续会打开现有文件，保留双方的内容。"),"打开文件"))return;
                await Call("memory-open",new{choice="resume"});
            }
            PanelStatus("保存文件后点完成同步。");
        }));
        PageActions.Children.Add(ActionButton("完成",FinishPanel,true));
        PanelStatus(warning??"每条最多 240 个字",warning!=null);
    }
}
