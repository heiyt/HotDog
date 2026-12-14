package org.animehead.xiaowei;

import android.Manifest;
import android.app.Activity;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.ClipData;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.util.Base64;
import android.view.View;
import android.widget.FrameLayout;
import android.webkit.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.concurrent.*;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import java.security.KeyStore;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

public final class MainActivity extends Activity {
    private static final Uri NOTES=Uri.parse("content://org.animehead.xiaowei.memory/notes")
        .buildUpon().appendPath("记忆.txt").build();
    public static final class MemoryProvider extends android.content.ContentProvider {
        @Override public boolean onCreate(){return true;}
        @Override public String getType(Uri uri){return NOTES.equals(uri)?"text/plain":null;}
        private File notes(){return new File(getContext().getFilesDir(),"记忆.txt");}
        @Override public android.database.Cursor query(Uri uri,String[] columns,String selection,
                String[] args,String sort){
            if(!NOTES.equals(uri))throw new IllegalArgumentException();
            if(columns==null)columns=new String[]{"_display_name","_size"};
            android.database.MatrixCursor cursor=new android.database.MatrixCursor(columns);
            android.database.MatrixCursor.RowBuilder row=cursor.newRow();
            for(String col:columns){
                if("_display_name".equals(col))row.add("记忆.txt");
                else if("_size".equals(col))row.add(notes().length());
                else row.add(null);
            }
            return cursor;
        }
        @Override public android.os.ParcelFileDescriptor openFile(Uri uri,String mode) throws FileNotFoundException{
            if(!NOTES.equals(uri)||!notes().isFile())throw new FileNotFoundException();
            return android.os.ParcelFileDescriptor.open(notes(),android.os.ParcelFileDescriptor.parseMode(mode));
        }
        @Override public Uri insert(Uri u,android.content.ContentValues v){throw new UnsupportedOperationException();}
        @Override public int update(Uri u,android.content.ContentValues v,String s,String[] a){throw new UnsupportedOperationException();}
        @Override public int delete(Uri u,String s,String[] a){throw new UnsupportedOperationException();}
    }
    private static final int NOTICE=53;
    private static final String CHANNEL="hotdog_voice_login";
    public static final class BootReceiver extends BroadcastReceiver {
        @Override public void onReceive(Context c,Intent event){
            if(!Intent.ACTION_BOOT_COMPLETED.equals(event.getAction()) ||
                !c.getSharedPreferences(CHANNEL,0).getBoolean("enabled",false))return;
            NotificationManager manager=c.getSystemService(NotificationManager.class);
            if(!manager.areNotificationsEnabled())return;
            manager.createNotificationChannel(new NotificationChannel(CHANNEL,"开机语音提醒",NotificationManager.IMPORTANCE_LOW));
            Intent open=new Intent(c,MainActivity.class).setAction("org.animehead.xiaowei.WAIT")
                .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP|Intent.FLAG_ACTIVITY_SINGLE_TOP);
            PendingIntent action=PendingIntent.getActivity(c,NOTICE,open,PendingIntent.FLAG_IMMUTABLE|PendingIntent.FLAG_UPDATE_CURRENT);
            Notification message=new Notification.Builder(c,CHANNEL)
                .setSmallIcon(android.R.drawable.ic_btn_speak_now)
                .setContentTitle("热狗 · 语音对话")
                .setContentText("点此打开语音页，等待唤醒或手动开始")
                .setAutoCancel(true).setContentIntent(action).build();
            manager.notify(NOTICE,message);
        }
    }
    @Override protected void onNewIntent(Intent intent){
        super.onNewIntent(intent);
        if(web!=null && "org.animehead.xiaowei.WAIT".equals(intent.getAction())
              && getSharedPreferences(CHANNEL,0).getBoolean("enabled",false)){
            web.evaluateJavascript("if(typeof tab==='function'&&data?.voice?.startVoice&&!$('panel').open)tab(true)",null);
        }
    }
    static { System.loadLibrary("hotdog_android"); }
    private static native byte[] request(String dir, String route, byte[] body);
    // Native-only entry point. No decrypted key is passed back to JavaScript.
    private static byte[] protectKeys(boolean seal, byte[] data) throws Exception {
        final String alias="xiaowei.apikeys.v1";
        KeyStore ks=KeyStore.getInstance("AndroidKeyStore");
        ks.load(null);
        SecretKey key=(SecretKey)ks.getKey(alias,null);
        if(key==null){
            if(!seal)return null;
            KeyGenerator gen=KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES,"AndroidKeyStore");
            gen.init(new KeyGenParameterSpec.Builder(alias,KeyProperties.PURPOSE_ENCRYPT|KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setKeySize(256)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build());
            key=gen.generateKey();
        }
        Cipher cipher=Cipher.getInstance("AES/GCM/NoPadding");
        if(seal){
            cipher.init(Cipher.ENCRYPT_MODE,key);
            byte[] iv=cipher.getIV();
            if(iv.length!=12)return null;
            byte[] encrypted=cipher.doFinal(data);
            byte[] result=Arrays.copyOf(iv,iv.length+encrypted.length);
            System.arraycopy(encrypted,0,result,iv.length,encrypted.length);
            return result;
        }
        if(data.length<28)return null;
        cipher.init(Cipher.DECRYPT_MODE,key,new GCMParameterSpec(128,data,0,12));
        return cipher.doFinal(data,12,data.length-12);
    }
    // A synthetic HTTPS origin for Android WebView. Every resource is served from the APK.
    private static final String HOME = "https://hotdog.invalid/";
    private WebView web;
    private String dataDir;
    private final Bridge bridge=new Bridge();
    private PermissionRequest pending;
    private static final int PICK_CHARACTER=9;
    private ValueCallback<Uri[]> picker;

    private void finishPicker(Uri[] files){
        ValueCallback<Uri[]> callback=picker;
        picker=null;
        if(callback!=null)callback.onReceiveValue(files);
    }

    // A picker can be provided by another app. Only accept explicit read
    // grants and never let it nominate this application's private provider.
    private Uri[] selectedDocuments(Intent data){
        ClipData clip=data.getClipData();
        int count=clip==null?1:clip.getItemCount();
        if(count<1||count>3)return null;
        Uri[] files=new Uri[count];
        for(int i=0;i<count;i++){
            Uri uri=clip==null?data.getData():clip.getItemAt(i).getUri();
            if(uri==null||!"content".equals(uri.getScheme()))return null;
            String authority=uri.getAuthority();
            if(authority==null||authority.isEmpty()||authority.contains("@")
                    ||NOTES.getAuthority().equalsIgnoreCase(authority))return null;
            if(checkUriPermission(uri,android.os.Process.myPid(),android.os.Process.myUid(),
                    Intent.FLAG_GRANT_READ_URI_PERMISSION)!=PackageManager.PERMISSION_GRANTED)return null;
            files[i]=uri;
        }
        return files;
    }

    @Override protected void onActivityResult(int code,int result,Intent data){
        super.onActivityResult(code,result,data);
        if(code!=PICK_CHARACTER||picker==null)return;
        Uri[] files=null;
        if(result==RESULT_OK&&data!=null){
            try{files=selectedDocuments(data);}
            catch(RuntimeException ignored){ /* Malformed picker result. */ }
            if(files==null)android.widget.Toast.makeText(this,"请从系统文件中选择三个可读取的形象文件。",
                android.widget.Toast.LENGTH_LONG).show();
        }
        finishPicker(files);
    }
    private final ExecutorService pool = new ThreadPoolExecutor(4, 4, 0, TimeUnit.SECONDS,
        new ArrayBlockingQueue<>(16));
    private final class Bridge {
        @JavascriptInterface public void openNotes(){
            runOnUiThread(()->{
                for(String action:new String[]{Intent.ACTION_EDIT,Intent.ACTION_VIEW}){
                    Intent viewer=new Intent(action).setDataAndType(NOTES,"text/plain")
                        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                    if(Intent.ACTION_EDIT.equals(action))viewer.addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
                    try{startActivity(viewer);return;}
                    catch(android.content.ActivityNotFoundException|SecurityException ignored){}
                }
                android.widget.Toast.makeText(MainActivity.this,"未找到文本编辑器，可点每条记忆旁的编辑。",
                    android.widget.Toast.LENGTH_LONG).show();
            });
        }
        @JavascriptInterface public void bootNotice(boolean enabled){
            boolean prior=getSharedPreferences(CHANNEL,0).getBoolean("enabled",false);
            getSharedPreferences(CHANNEL,0).edit().putBoolean("enabled",enabled).apply();
            if(!enabled)getSystemService(NotificationManager.class).cancel(NOTICE);
            else if(!prior && Build.VERSION.SDK_INT>=33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)!=PackageManager.PERMISSION_GRANTED){
                runOnUiThread(()->requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS},8));
            }
        }
        private final String owner=UUID.randomUUID().toString();
        private int call;
        private boolean foreground;
        private String exchange(int id,String cmd){
            byte[] input=(owner+"-"+id+":"+cmd).getBytes(StandardCharsets.UTF_8);
            return new String(request(dataDir,"native-seed",input),StandardCharsets.UTF_8);
        }
        synchronized void foreground(boolean value){
            foreground=value;
            if(!value && call!=0){
                try{ exchange(call,"close"); }catch(RuntimeException ignored){}
                call=0;
            }
        }
        @JavascriptInterface public synchronized String seed(int id,String cmd){
            try{
                boolean start="start".equals(cmd);
                if(!foreground||id<=0||cmd==null||cmd.length()>856||(start?call!=0:id!=call))
                    throw new IllegalStateException("通话已结束，请重新开始");
                String value=exchange(id,cmd);
                if(start)call=id;
                if("close".equals(cmd))call=0;
                return value;
            }catch(RuntimeException e){
                return "[{\"type\":\"error\",\"message\":"+org.json.JSONObject.quote(e.getMessage())+"}]";
            }
        }
        @JavascriptInterface public void closeApp() { runOnUiThread(MainActivity.this::finish); }
        @JavascriptInterface public void post(int id, String route, String value) {
            if("native-seed".equals(route)){fail(id,"不支持的操作");return;}
            try {
                pool.execute(() -> {
                    try {
                        byte[] input = route.equals("asr") ? Base64.decode(value, Base64.NO_WRAP)
                            : value.getBytes(StandardCharsets.UTF_8);
                        byte[] output = request(dataDir,route,input);
                        send(id,true,output);
                    } catch (IllegalStateException e) {
                        fail(id,e.getMessage());
                    } catch (RuntimeException e) {
                        fail(id,"无法读取请求");
                    }
                });
            } catch (RejectedExecutionException e) { fail(id,"服务忙，请稍候"); }
        }
        private void fail(int id, String error) {
            send(id,false,String.valueOf(error).getBytes(StandardCharsets.UTF_8));
        }
        private void send(int id, boolean success, byte[] bytes) {
            String result = "window.hotdogResult("+id+","+success+",'"
                + Base64.encodeToString(bytes,Base64.NO_WRAP)+"')";
            runOnUiThread(() -> {if(web!=null) web.evaluateJavascript(result,null);});
        }
    }
    private static boolean trusted(Uri uri) {
        return "https".equals(uri.getScheme()) && "hotdog.invalid".equals(uri.getAuthority());
    }
    private final class Assets extends WebViewClient {
        @Override public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest r) {
            return true;
        }
        @Override public WebResourceResponse shouldInterceptRequest(WebView v, WebResourceRequest req) {
            Uri uri = req.getUrl();
            // The character importer and chat portraits use local SVG data
            // images. Keep navigation and all external URLs blocked.
            if(!req.isForMainFrame() && "data".equals(uri.getScheme())
                    && uri.toString().startsWith("data:image/svg+xml;charset=utf-8,"))return null;
            if (trusted(uri)) {
                String path = uri.getPath();
                String file = path==null||path.length()<=1 ? "index.html" : path.substring(1);
                String mime=null;
                if(file.matches("[a-z0-9.-]+")){
                    if("index.html".equals(file))mime="text/html";
                    else if("style.css".equals(file))mime="text/css";
                    else if("icon.svg".equals(file))mime="image/svg+xml";
                    else if(file.endsWith(".js"))mime="text/javascript";
                    else if(file.endsWith(".wasm"))mime="application/wasm";
                    else if(file.endsWith(".onnx"))mime="application/octet-stream";
                    else if("kws-tokens.txt".equals(file))mime="text/plain";
                }
                if (mime!=null) try {
                    Map<String,String> headers=new HashMap<>();
                    headers.put("Content-Security-Policy","default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; connect-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; media-src blob:; frame-src 'none'; base-uri 'none'");
                    headers.put("Cache-Control","no-store");
                    return new WebResourceResponse(mime,mime.startsWith("text/")?"utf-8":null,200,"OK",headers,getAssets().open(file));
                } catch(IOException ignored) {}
            }
            return new WebResourceResponse("text/plain","utf-8",403,"Denied",null,new ByteArrayInputStream(new byte[0]));
        }
    }
    private void answer(PermissionRequest r) {
        if (bridge.foreground && !isFinishing() && checkSelfPermission(Manifest.permission.RECORD_AUDIO)==PackageManager.PERMISSION_GRANTED)
            r.grant(new String[]{PermissionRequest.RESOURCE_AUDIO_CAPTURE});
        else r.deny();
    }
    @Override public void onRequestPermissionsResult(int code,String[] names,int[] results) {
        super.onRequestPermissionsResult(code,names,results);
        if(code==7 && pending!=null){answer(pending); pending=null;}
        if(code==8 && (results.length==0||results[0]!=PackageManager.PERMISSION_GRANTED))
            android.widget.Toast.makeText(this,"未获通知权限，请手动打开热狗进入语音页",android.widget.Toast.LENGTH_LONG).show();
    }
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        // Resolve the private directory once, outside the 20 ms audio loop.
        dataDir=getFilesDir().getAbsolutePath();
        getSystemService(NotificationManager.class).cancel(NOTICE);
        web=new WebView(this);
        web.setBackgroundColor(0xfff6f8f7);
        WebSettings s=web.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(false);
        s.setMediaPlaybackRequiresUserGesture(false);
        web.setWebViewClient(new Assets());
        web.setWebChromeClient(new WebChromeClient(){
            @Override public boolean onShowFileChooser(WebView view,ValueCallback<Uri[]> callback,
                    FileChooserParams params){
                if(picker!=null||isFinishing()||!HOME.equals(view.getUrl())
                        ||params.getMode()!=FileChooserParams.MODE_OPEN_MULTIPLE){
                    callback.onReceiveValue(null);
                    return true;
                }
                picker=callback;
                // Some document providers label SVG or JSON as plain text.
                // The bundled importer checks type, size and structure.
                Intent pick=new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                    .setType("*/*").putExtra(Intent.EXTRA_ALLOW_MULTIPLE,true);
                try{startActivityForResult(pick,PICK_CHARACTER);}
                catch(android.content.ActivityNotFoundException|SecurityException e){
                    finishPicker(null);
                    android.widget.Toast.makeText(MainActivity.this,"无法打开系统文件选择器。",
                        android.widget.Toast.LENGTH_LONG).show();
                }
                return true;
            }
            @Override public void onPermissionRequest(PermissionRequest r) {
                if(!bridge.foreground || !trusted(r.getOrigin()) || pending!=null ||
                    !Arrays.asList(r.getResources()).contains(PermissionRequest.RESOURCE_AUDIO_CAPTURE)) {
                    r.deny(); return;
                }
                if(checkSelfPermission(Manifest.permission.RECORD_AUDIO)==PackageManager.PERMISSION_GRANTED) answer(r);
                else {pending=r; requestPermissions(new String[]{Manifest.permission.RECORD_AUDIO},7);}
            }
            @Override public void onPermissionRequestCanceled(PermissionRequest r) {
                if(r==pending)pending=null;
            }
        });
        web.addJavascriptInterface(bridge,"HotDogAndroid");
        FrameLayout page=new FrameLayout(this);
        page.setBackgroundColor(0xfffaf9fe);
        page.addView(web);
        getWindow().getDecorView().setSystemUiVisibility(
            View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR);
        getWindow().setStatusBarColor(0xfffaf9fe);
        getWindow().setNavigationBarColor(0xfffaf9fe);
        if(Build.VERSION.SDK_INT>=35){
            page.setOnApplyWindowInsetsListener((view,insets)->{
                android.graphics.Insets pad=insets.getInsets(android.view.WindowInsets.Type.systemBars()
                    |android.view.WindowInsets.Type.displayCutout()|android.view.WindowInsets.Type.ime());
                view.setPadding(pad.left,pad.top,pad.right,pad.bottom);
                return android.view.WindowInsets.CONSUMED;
            });
        }
        setContentView(page);
        web.loadUrl(HOME);
    }
    @Override protected void onStart(){
        super.onStart();
        bridge.foreground(true);
    }
    @Override protected void onStop(){
        bridge.foreground(false);
        if(pending!=null){pending.deny();pending=null;}
        if(web!=null)web.evaluateJavascript("if(typeof endVoice==='function'){endVoice();desktopAudio?.close()}",null);
        super.onStop();
    }
    @Override protected void onDestroy() {
        bridge.foreground(false);
        finishPicker(null);
        if(pending!=null){pending.deny();pending=null;}
        pool.shutdownNow();
        web.removeJavascriptInterface("HotDogAndroid");
        web.destroy();
        web=null;
        super.onDestroy();
    }
}
