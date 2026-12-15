using Microsoft.UI.Xaml.Controls;
using System;

namespace HotDog;

public sealed partial class MainWindow
{
    private enum Activity { Idle, Waiting, Busy, Speaking, Error }
    private Activity? badgeActivity;
    private string badgeEngine="", badgePhase="";

    // Report what the local session is doing. A configured key is no proof
    // that the cloud is reachable, and classic and duplex use different services.
    private void TextStatus()
    {
        var chat=state["services"]?["chat"];
        string model=S(chat?["model"]).Trim();
        bool configured=Uri.TryCreate(S(chat?["url"]),UriKind.Absolute,out var url) && model!="";
        bool needsKey=url?.Host=="api.deepseek.com" && !Yes(state["keyed"]?["chat"]);
        string phase=!configured?"待配置":needsKey?"缺密钥":"待输入";
        Badge(model==""?"文字":model,request!=null?"思考中":phase,request!=null?Activity.Busy:Activity.Idle);
    }

    private void VoiceStatus(bool talking,bool arming)
    {
        string engine=S(state["voice"]?["engine"])=="seeduplex"?"豆包":"经典语音";
        var phase=S(status["phase"]);
        if(Yes(status["armed"]))Badge(engine,"待唤醒",Activity.Waiting);
        else if(phase.EndsWith(" · 即将返回待唤醒",StringComparison.Ordinal))Badge(engine,"异常",Activity.Error);
        else if(Yes(status["starting"])||arming)Badge(engine,"准备中",Activity.Busy);
        else if(!talking) {
            if(!Yes(status["running"]) && phase!="")Badge(engine,"启动失败",Activity.Error);
            else Badge(engine,"待开始",Activity.Idle);
        }else{
            var (label,activity)=phase switch {
                "我在听"=>("聆听中",Activity.Waiting),
                "正在说话"=>("正在说话",Activity.Speaking),
                "正在思考"=>("思考中",Activity.Busy),
                "正在识别"=>("识别中",Activity.Busy),
                "正在连接豆包"=>("连接中",Activity.Busy),
                "正在准备语音"=>("准备中",Activity.Busy),
                _ when phase.Contains("失败")||phase.Contains("超时")||phase.Contains("中断")=>("异常",Activity.Error),
                _=>("对话中",Activity.Waiting)};
            Badge(engine,label,activity);
        }
    }

    private void Badge(string engine,string phase,Activity activity)
    {
        if(engine==badgeEngine && phase==badgePhase && activity==badgeActivity)return;
        badgeEngine=engine;badgePhase=phase;badgeActivity=activity;
        Model.Text=engine is "deepseek-chat" or "deepseek-flash"?"DeepSeek":engine;
        ModelPhase.Text="· "+phase;
        ToolTipService.SetToolTip(ModelBadge,engine+" · "+phase);
        Indicator.Fill=activity switch {
            Activity.Waiting=>Brush(22,153,119),Activity.Busy=>Brush(223,142,46),
            Activity.Speaking=>Accent,Activity.Error=>Brush(201,54,83),_=>Brush(144,140,165)};
    }
}
