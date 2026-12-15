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
        var activity=request!=null?Activity.Busy:phase=="待输入"?Activity.Waiting:Activity.Idle;
        Badge(model==""?"文字":model,request!=null?"思考中":phase,activity);
    }

    private void VoiceStatus(bool arming)
    {
        var cfg=state["voice"];
        string engine=S(cfg?["engine"])=="seeduplex"?"豆包":
            S(cfg?["asrProvider"])=="doubao"?"豆包识别":"经典语音";
        var label=S(status["summary"]);
        if(label=="")label=arming?"准备中":"待开始";
        Badge(engine,label,label switch {
            "聆听中" or "待唤醒"=>Activity.Waiting,
            "正在说话"=>Activity.Speaking,
            "思考中" or "识别中" or "连接中" or "准备中"=>Activity.Busy,
            "异常" or "启动失败" or "未连接"=>Activity.Error,
            _=>Activity.Idle});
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
