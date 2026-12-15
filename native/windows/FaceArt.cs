using System;
using System.Threading.Tasks;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Storage.Streams;

namespace HotDog;

// Keep each animated part in a single high-resolution texture. A glint, iris
// and outline then move as one, even at non-integer DPI or during a blink.
internal sealed record FaceArt(SvgImageSource Eye, SvgImageSource LeftBrow, SvgImageSource RightBrow,
    SvgImageSource Closed, SvgImageSource DogSmile, SvgImageSource Smile, SvgImageSource Frown, SvgImageSource DogMouth, SvgImageSource Mouth)
{
    internal static async Task<FaceArt> Create()
    {
        var eye=await Render(32,40,"""
            <defs><linearGradient id="iris" x2="0" y2="1"><stop stop-color="#61362C"/><stop offset=".52" stop-color="#301B26"/><stop offset="1" stop-color="#542C2A"/></linearGradient></defs>
            <ellipse cx="16" cy="20" rx="14" ry="17" fill="url(#iris)"/>
            <path d="M6 29Q16 37 26 29Q16 42 6 29Z" fill="#A95C38"/>
            <circle cx="11" cy="13" r="5.25" fill="white"/>
            <circle cx="21.5" cy="21.5" r="2.4" fill="#FFF6DE"/>
            """);
        // The dog's upper lip touches its nose. Imported portraits may have
        // a moustache or little space between the mouth and the chin.
        static Task<SvgImageSource> Jaw(string lip)=>Render(44,38,$"""
            <path d="M4 3 {lip} C40 19 34 30 22 30 C10 30 4 19 4 3Z" fill="#49202A"/>
            <path d="M11 22 Q22 15 33 22 C30 30 14 30 11 22Z" fill="#FF8599"/>
            """);
        return new FaceArt(eye,
            await Line(26,14,"M4 9 Q12 2 22 7","#81412C"),
            await Line(26,14,"M4 7 Q14 2 22 9","#81412C"),
            await Line(34,22,"M4 15 Q17 -3 30 15","#492728"),
            await Line(44,16,"M3 3 Q12 14 22 3 Q32 14 41 3","#522829"),
            await Line(44,16,"M5 3 Q22 17 39 3","#522829"),
            await Line(44,16,"M7 9 Q22 -2 37 9","#522829"),
            await Jaw("Q13 9 22 0 Q31 9 40 3"),await Jaw("Q22 10 40 3"));
    }

    private static Task<SvgImageSource> Line(int width,int height,string path,string color) =>
        Render(width,height,$"""<path d="{path}" fill="none" stroke="{color}" stroke-width="4.6" stroke-linecap="round"/>""");

    private static async Task<SvgImageSource> Render(int width,int height,string art)
    {
        using var stream=new InMemoryRandomAccessStream();
        using var writer=new DataWriter(stream);
        writer.WriteString($"""<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">{art}</svg>""");
        await writer.StoreAsync();
        stream.Seek(0);
        var source=new SvgImageSource { RasterizePixelWidth=width*2, RasterizePixelHeight=height*2 };
        if(await source.SetSourceAsync(stream)!=SvgImageSourceLoadStatus.Success)
            throw new InvalidOperationException("无法加载角色表情");
        return source;
    }
}
