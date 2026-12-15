using System;
using System.Text.Json.Nodes;
using System.Threading.Tasks;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media.Animation;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Storage.Streams;
using static HotDog.Core;

namespace HotDog;

public sealed partial class MainWindow
{
    private bool animating, interpolating;
    private int skinRevision;
    private long lastFrame;
    private double jawTarget, browTarget, leftTarget=1, rightTarget=1;

    private readonly Storyboard idleMotion=new(), dogMotion=new(), logoMotion=new();
    private readonly bool motionEnabled=new Windows.UI.ViewManagement.UISettings().AnimationsEnabled;
    private long restStart;
    private double tilt, lift, glance, raise, sadBlend;
    private bool builtin;
    private string expression="";

    // Independent compositor timelines keep running while the UI is busy with
    // speech or storage. Asymmetric keyframes keep the ears out of lockstep.
    private static void Loop(Storyboard group,DependencyObject target,string property,params (double seconds,double value)[] keys)
    {
        var track=new DoubleAnimationUsingKeyFrames { RepeatBehavior=RepeatBehavior.Forever };
        foreach(var (time,value) in keys)
            track.KeyFrames.Add(new EasingDoubleKeyFrame { KeyTime=TimeSpan.FromSeconds(time), Value=value,
                EasingFunction=new SineEase{EasingMode=EasingMode.EaseInOut} });
        Storyboard.SetTarget(track,target);
        Storyboard.SetTargetProperty(track,property);
        group.Children.Add(track);
    }
    private void SetupMotion()
    {
        if(!motionEnabled)return;
        Loop(logoMotion,LogoTilt,"Angle",(0,0),(2.4,0),(2.86,-7),(3.32,2),(3.79,0),(6.95,0));
        Loop(dogMotion,Wag,"Angle",(0,-5),(.36,12),(.75,-6),(1.09,11),(1.48,-4),(2.42,2),(3.18,-5));
        Loop(dogMotion,Sway,"Angle",(0,0),(1.94,2.2),(4.3,-1.75),(5.76,0),(6.73,0));
        Loop(dogMotion,EarL,"Angle",(0,0),(1.69,0),(1.88,11),(2.12,-3),(2.37,2),(2.72,0),(5.48,0));
        Loop(dogMotion,EarR,"Angle",(0,0),(1.81,0),(2.05,-7),(2.32,2),(2.62,0),(6.26,0));
        Loop(idleMotion,Gaze,"TranslateX",(0,0),(1.83,0),(2.09,3.3),(3.18,3.3),(3.55,0),(6.31,0),(6.56,-3.2),(7.62,-3.2),(7.98,0));
        logoMotion.Begin();
    }

    private static async Task<BitmapImage> Decode(JsonNode picture)
    {
        var bytes=Convert.FromBase64String(S(picture));
        using var stream=new InMemoryRandomAccessStream();
        using var writer=new DataWriter(stream);
        writer.WriteBytes(bytes);
        await writer.StoreAsync();
        stream.Seek(0);
        var image=new BitmapImage();
        await image.SetSourceAsync(stream);
        return image;
    }

    private static void Position(CompositeTransform layer, JsonNode anchor, double x, double y)
    {
        double scale=anchor[2]!.GetValue<double>();
        layer.ScaleX=layer.ScaleY=scale;
        layer.TranslateX=anchor[0]!.GetValue<double>()-x*scale;
        layer.TranslateY=anchor[1]!.GetValue<double>()-y*scale;
    }

    // Swap the full portrait only after every layer has been decoded.
    private readonly Lazy<Task<FaceArt>> features=new(FaceArt.Create);

    private async Task LoadPortrait()
    {
        int revision=++skinRevision;
        var detail=features.Value;
        var parts=await Call("portrait");
        var layers=parts["layers"];
        var body=await Decode(layers?["head"]??parts["png"]!);
        var icon=await Decode(parts["icon"]!);
        var baseImage=layers==null?null:await Decode(layers["base"]!);
        var tail=layers==null?null:await Decode(layers["tail"]!);
        var left=layers==null?null:await Decode(layers["leftEar"]!);
        var right=layers==null?null:await Decode(layers["rightEar"]!);
        var art=await detail;
        if(closed || revision!=skinRevision)return;
        Position(EyeRig,parts["eyes"]!,72,50);
        Position(MouthRig,parts["mouth"]!,22,4);
        builtin=layers!=null;
        LeftEyeArt.Source=RightEyeArt.Source=art.Eye;
        LeftBrowArt.Source=art.LeftBrow;
        RightBrowArt.Source=art.RightBrow;
        SmileL.Source=SmileR.Source=art.Closed;
        Grin.Source=builtin?art.DogSmile:art.Smile;
        MouthArt.Source=builtin?art.DogMouth:art.Mouth;
        Frown.Source=art.Frown;
        if(animating && motionEnabled){
            if(builtin)dogMotion.Begin();else dogMotion.Stop();
        }
        Pose.CenterX=parts["mouth"]![0]!.GetValue<double>();
        Microsoft.UI.Xaml.Controls.Canvas.SetTop(Cue,builtin?20:0);
        Microsoft.UI.Xaml.Controls.Canvas.SetLeft(Cue,builtin?245:274);
        expression="";
        Torso.Source=baseImage;
        Tail.Source=tail;
        LeftFlap.Source=left;
        RightFlap.Source=right;
        Dog.Source=body;
        Logo.Source=icon;
        Portrait.Opacity=1;
    }

    private void Animate(bool show)
    {
        if(animating==show)return;
        animating=show;
        if(show){
            if(!motionEnabled)return;
            if(builtin)dogMotion.Begin();
            idleMotion.Begin();
            Breathing.Begin();
            Blinking.Begin();
        }else{
            idleMotion.Stop();dogMotion.Stop();
            Breathing.Stop();
            Blinking.Stop();
            expression="";
            StopInterpolation();
        }
    }

    private void SetPose(string mood,int level)
    {
        if(!animating)return;
        // Smooth the measured playback level, with a small noise floor.
        jawTarget=Math.Sqrt(Math.Clamp((level-2)/98.0,0,1))*(builtin?1:.77);
        if(mood=="neutral" && motionEnabled){
            if(restStart==0)restStart=Environment.TickCount64;
            long elapsed=Environment.TickCount64-restStart-4600;
            if(elapsed>=0 && elapsed%13100<3600)mood="bored";
        }else restStart=0;
        if(expression!=mood){
            expression=mood;
            (tilt,lift)=mood switch {
                "listen"=>(5,-4),"thinking"=>(7,-3),"bored"=>(-5,4),"happy"=>(-3,-5),
                "sad"=>(-6,6),"angry"=>(0,5),"surprised"=>(0,-8),"sweet"=>(-6,-4),
                "playful"=>(7,-4),"sleepy"=>(5,5),"comfort"=>(-4,1),_=>(0,0)};
            if(!builtin){tilt*=.30;lift*=.40;}
            if(!motionEnabled)tilt=lift=0;
            glance=mood=="thinking"?-4:mood=="bored"?3:0;
            raise=mood switch {"listen"=>-4,"surprised"=>-8,"angry"=>6,"bored"=>4,_=>0};
            browTarget=mood switch {"sad" or "comfort"=>-23,"angry"=>24,"thinking"=>-12,_=>0};
            leftTarget=mood switch {"happy" or "comfort"=>0,"sleepy"=>.12,"bored"=>.63,"sweet"=>1.09,"surprised"=>1.17,"angry"=>.74,_=>1};
            rightTarget=mood=="playful"?0:leftTarget;
            Cue.Text=mood switch {"thinking"=>"···","happy"=>"✦","sweet"=>"♥","sleepy"=>"zᶻ","angry"=>"!", "surprised"=>"!","playful"=>"✧",_=>""};
            Cue.Foreground=mood switch {"sweet" or "angry"=>Brush(242,104,137),"happy" or "surprised"=>Brush(242,163,51),_=>Brush(143,115,226)};
            Cue.Opacity=0;
        }else if(jawTarget==Jaw.ScaleY && !interpolating)return;
        if(interpolating)return;
        interpolating=true;
        lastFrame=Environment.TickCount64;
        CompositionTarget.Rendering+=Interpolate;
    }

    private void StopInterpolation()
    {
        if(!interpolating)return;
        CompositionTarget.Rendering-=Interpolate;
        interpolating=false;
    }

    // Only subscribe while a feature is moving. Breathing and blinking run
    // independently of the voice status timer and any pending network reply.
    private void Interpolate(object? sender,object args)
    {
        long now=Environment.TickCount64;
        double dt=Math.Clamp(now-lastFrame,1,90);
        lastFrame=now;
        double Step(double current,double target,double ms) =>
            Math.Abs(target-current)<.003 ? target : target+(current-target)*Math.Exp(-dt/ms);
        Pose.Rotation=Step(Pose.Rotation,tilt,132);
        Pose.TranslateY=Step(Pose.TranslateY,lift-jawTarget*2,103);
        Gaze.TranslateY=Step(Gaze.TranslateY,glance,76);
        Brows.Y=Step(Brows.Y,raise,83);
        Cue.Opacity=Step(Cue.Opacity,Cue.Text==""?0:1,95);
        Jaw.ScaleX=Step(Jaw.ScaleX,expression=="surprised"?.74:1,60);
        sadBlend=Step(sadBlend,expression is "sad" or "angry"?1:0,55);
        Jaw.ScaleY=Step(Jaw.ScaleY,jawTarget,jawTarget>Jaw.ScaleY?31:55);
        // Only one lip contour is visible when the mouth opens. Keep the
        // upper lip anchored even for packs whose chin is close to the mouth.
        double closedLip=Math.Clamp(1-Jaw.ScaleY*6,0,1);
        Frown.Opacity=closedLip*sadBlend;
        Grin.Opacity=closedLip*(1-sadBlend);
        MouthArt.Opacity=1-closedLip;
        BrowL.Angle=Step(BrowL.Angle,browTarget,60);
        BrowR.Angle=-BrowL.Angle;
        LeftEye.ScaleY=Step(LeftEye.ScaleY,leftTarget,41);
        RightEye.ScaleY=Step(RightEye.ScaleY,rightTarget,41);
        SmileL.Opacity=Math.Clamp(1-LeftEye.ScaleY*6,0,1);
        SmileR.Opacity=Math.Clamp(1-RightEye.ScaleY*6,0,1);
        if(sadBlend==(expression is "sad" or "angry"?1:0) &&
           Pose.Rotation==tilt && Pose.TranslateY==lift-jawTarget*2 && Gaze.TranslateY==glance &&
           Brows.Y==raise && Cue.Opacity==(Cue.Text==""?0:1) && Jaw.ScaleX==(expression=="surprised"?.74:1) &&
           Jaw.ScaleY==jawTarget && LeftEye.ScaleY==leftTarget &&
           RightEye.ScaleY==rightTarget && BrowL.Angle==browTarget)StopInterpolation();
    }
}
