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
    private Func<string?> AddSpeaker(StackPanel page,JsonNode field,Dictionary<string,Func<string>> inputs)
    {
        var panel=Card(page,"声纹筛选");
        var status=Caption("");
        var toggle=new ToggleSwitch { Header="启用声纹筛选", IsOn=S(field["value"])=="true" };
        bool enrolled=Yes(field["enrolled"]);
        string? draft=null;
        inputs["voice.speakerFilter"]=()=>toggle.IsOn?"true":"false";
        panel.Children.Add(toggle);
        panel.Children.Add(status);
        Button record=null!, clear=null!;
        record=ActionButton("录入声纹",async()=>{
            if(!await Dialog("录入我的声纹",Label("将结束当前通话并使用麦克风 4 秒。请在安静处连续说一句话。录音仅用于本机计算，不会上传。"),"开始录入"))return;
            status.Text="录入中，请连续说话 4 秒…";
            record.IsEnabled=clear.IsEnabled=toggle.IsEnabled=false;
            PageTabs.IsHitTestVisible=false;
            try {
                var result=await Call("speaker-enroll");
                draft=S(result["profile"]);
                toggle.IsOn=true;
            } finally {
                record.IsEnabled=clear.IsEnabled=PageTabs.IsHitTestVisible=true;
                Refresh();
            }
        },true);
        clear=ActionButton("删除声纹",()=>{
            draft=""; toggle.IsOn=false; Refresh(); return Task.CompletedTask;
        });
        void Refresh(){
            bool available=draft==null?enrolled:draft.Length>0;
            status.Text=draft==null?(enrolled?"已录入，可随时暂停筛选。":"还没有声纹，先录入一段自己的声音。"):
                available?"已录入，保存设置后生效。":"待删除，取消设置可保留原声纹。";
            toggle.IsEnabled=available;
            record.Content=available?"重新录入":"录入声纹";
            clear.Visibility=available?Visibility.Visible:Visibility.Collapsed;
        }
        panel.Children.Add(record);
        panel.Children.Add(clear);
        Refresh();
        var note=Card(page,"使用说明");
        note.Children.Add(Caption("两种语音模式都可用。仅在本机加密保存特征，不保留录音。筛选会增加约 0.7 秒延迟，可能误判，不能用于身份认证。"));
        if(Yes(field["external"]))note.Children.Add(Caption("已设置 HOTDOG_SPEAKER_WAV。关闭此开关后仍会使用外部样本，取消环境变量并重启可完全关闭。"));
        return ()=>draft;
    }
}
