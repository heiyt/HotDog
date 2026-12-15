package org.animehead.xiaowei

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.BitmapFactory
import android.os.Bundle
import android.util.Base64
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts.*
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.List
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.*
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.*
import androidx.compose.ui.window.Dialog
import kotlinx.coroutines.*
import org.json.*
import java.util.UUID

private val violet=Color(0xff6757df)
private val ink=Color(0xff28253f)
private val grey=Color(0xff77748d)
private val pale=Color(0xffefedff)
private val pill=RoundedCornerShape(28.dp)
private fun JSONArray.items()=List(length()){getJSONObject(it)}
private fun params(vararg pairs:Pair<String,Any>)=JSONObject(pairs.toMap())

class MainActivity:ComponentActivity(){
    private var voice by mutableStateOf(false)
    private var wake by mutableStateOf(0)
    private var foreground by mutableStateOf(false)
    private fun exchange(route:String,body:JSONObject=JSONObject()):Any{
        val bytes=params("route" to route,"data" to body).toString().toByteArray()
        val result=JSONObject(String(Bridge.request(applicationContext,filesDir.absolutePath,bytes)))
        if(result.has("error")) error(result.getString("error"))
        return result.get("data")
    }
    private suspend fun call(route:String,body:JSONObject=JSONObject())=withContext(Dispatchers.IO){ exchange(route,body) }
    private fun notifyUser(message:String){Toast.makeText(this,message,Toast.LENGTH_LONG).show()}
    override fun onNewIntent(intent:Intent){
        super.onNewIntent(intent)
        if(intent.action=="org.animehead.xiaowei.WAIT")wake++
    }
    override fun onStart(){super.onStart();foreground=true}
    override fun onStop(){
        foreground=false
        voice=false
        runCatching{ exchange("stop") }
        super.onStop()
    }
    override fun onCreate(savedInstanceState:Bundle?){
        super.onCreate(savedInstanceState)
        androidx.core.view.WindowCompat.getInsetsController(window,window.decorView).apply{
            isAppearanceLightStatusBars=true
            isAppearanceLightNavigationBars=true
        }
        if(intent.action=="org.animehead.xiaowei.WAIT")wake++
        setContent{ MaterialTheme(colorScheme=lightColorScheme(primary=violet,onSurface=ink,surface=Color.White)){ Home() } }
    }

    @Composable private fun Home(){
        val scope=rememberCoroutineScope()
        var data by remember{mutableStateOf(JSONObject())}
        var status by remember{mutableStateOf(JSONObject())}
        var dialog by remember{mutableStateOf("")}
        var rows by remember{mutableStateOf(JSONArray())}
        var input by remember{mutableStateOf("")}
        var request by remember{mutableStateOf("")}
        var pending by remember{mutableStateOf("")}
        var revision by remember{mutableIntStateOf(0)}
        val list=rememberLazyListState()
        fun job(block:suspend ()->Unit){ scope.launch{
            try{block()}catch(e:CancellationException){throw e}catch(e:Exception){notifyUser(e.message?:"操作失败")}
        }}
        suspend fun refresh(){ data=call("state") as JSONObject }
        fun show(page:String)=job{
            if(page=="fields"||page=="chats")rows=call(page) as JSONArray
            if(page=="memory")refresh()
            dialog=page
        }
        fun start(direct:Boolean)=job{
            if(!foreground||!voice)return@job
            status=call("start",params("direct" to direct)) as JSONObject
            if(!voice||!foreground)call("stop")
        }
        var direct by remember{mutableStateOf(false)}
        val mic=rememberLauncherForActivityResult(RequestPermission()){if(it)start(direct)else notifyUser("请允许使用麦克风")}
        val notifications=rememberLauncherForActivityResult(RequestPermission()){if(!it)notifyUser("开机提醒需要通知权限")}
        fun listen(now:Boolean){
            direct=now
            if(checkSelfPermission(Manifest.permission.RECORD_AUDIO)==PackageManager.PERMISSION_GRANTED)start(now)
            else mic.launch(Manifest.permission.RECORD_AUDIO)
        }
        fun switch(on:Boolean){
            if(on==voice||request.isNotEmpty())return
            voice=on
            if(!on) job{call("stop");refresh()}
            else {
                val cfg=data.optJSONObject("voice")?:return
                val key=if(cfg.optString("engine")=="seeduplex")"seedWord" else "wakeWord"
                if(!cfg.isNull(key)&&cfg.optString(key).isNotBlank())listen(false)
            }
        }
        val importer=rememberLauncherForActivityResult(OpenMultipleDocuments()){files->if(files.isNotEmpty())job{
            val skin=withContext(Dispatchers.IO){
                require(files.size==3){"请选择 character.json、body.svg、icon.svg 三个文件"}
                JSONObject().apply{
                    for(file in files){
                        val name=contentResolver.query(file,arrayOf("_display_name"),null,null,null)?.use{it.moveToFirst();it.getString(0)}
                        val bytes=contentResolver.openInputStream(file)!!.use{stream->
                            val buffer=ByteArray(131073)
                            var n=0
                            while(n<buffer.size){
                                val count=stream.read(buffer,n,buffer.size-n)
                                if(count<0)break
                                n+=count
                            }
                            require(n<buffer.size){"形象文件过大"}
                            String(buffer,0,n,Charsets.UTF_8)
                        }
                        when(name){
                            "character.json"->put("rig",JSONObject(bytes))
                            "body.svg"->put("body",bytes)
                            "icon.svg"->put("icon",bytes)
                        }
                    }
                }
            }
            call("import",params("skin" to skin));revision++;notifyUser("已更换形象")
        }}
        LaunchedEffect(foreground,wake){
            if(foreground)job{
                if(request.isEmpty()&&(call("memory-sync") as? JSONObject)?.optBoolean("conflict")==true)notifyUser("记忆文件已改变，请在记忆中核对")
                refresh()
                if(wake>0&&data.getJSONObject("voice").optBoolean("startVoice")){wake=0;switch(true)}
            }
        }
        LaunchedEffect(voice,foreground){
            while(voice&&foreground){
                try{
                    status=call("status") as JSONObject
                    if(status.optBoolean("dirty"))refresh()
                }catch(e:Exception){if(e is CancellationException)throw e;notifyUser(e.message?:"语音异常");voice=false;call("stop")}
                delay(125)
            }
        }
        val messages=data.optJSONArray("messages")?.items()?:emptyList()
        LaunchedEffect(messages.size,pending,voice){if(!voice&&(messages.isNotEmpty()||pending!=""))list.scrollToItem(messages.size-1+if(pending!="")2 else 0)}
        val name=data.optString("name","热狗")
        val talking=status.optBoolean("running")&&!status.optBoolean("waiting")
        val running=voice&&talking
        BoxWithConstraints(Modifier.fillMaxSize().background(Brush.radialGradient(listOf(pale,Color(0xfffbfaff)))).safeDrawingPadding().imePadding()){
            val wide=maxWidth>maxHeight&&maxHeight<520.dp
            Column(Modifier.fillMaxSize(),horizontalAlignment=Alignment.CenterHorizontally){
                Row(Modifier.fillMaxWidth().background(Color.White).padding(horizontal=12.dp),verticalAlignment=Alignment.CenterVertically){
                    Avatar(revision,"icon",0,40.dp)
                    Text(name,Modifier.weight(1f).padding(start=6.dp),maxLines=1,fontSize=19.sp,fontWeight=FontWeight.Bold)
                    IconButton({show("chats")}){Icon(Icons.AutoMirrored.Filled.List,"历史聊天")}
                    IconButton({job{call("chat-new");switch(false);refresh()}}){Icon(Icons.Default.Add,"新建聊天")}
                    TextButton({show("memory")}){Text("记忆")}
                    IconButton({show("fields")}){Icon(Icons.Default.Settings,"设置")}
                }
                Row(Modifier.padding(vertical=5.dp).background(Color(0xffeeedf7),pill).padding(3.dp)){
                    listOf("文字","语音").forEachIndexed{i,label->
                        val active=voice==(i==1)
                        Text(label,Modifier.clip(pill).background(if(active)Color.White else Color.Transparent).clickable{switch(i==1)}.padding(25.dp,7.dp),color=if(active)violet else grey,fontWeight=FontWeight.SemiBold)
                    }
                }
                if(voice||(messages.isEmpty()&&pending=="")){
                    val mood=if(running)status.optString("mood","neutral") else "neutral"
                    val level=if(running)status.optInt("level") else 0
                    val dog:@Composable ()->Unit={
                        Avatar(revision,mood,if(level>35)2 else if(level>2)1 else 0,if(wide)160.dp else if(voice)238.dp else 196.dp)
                    }
                    val details:@Composable ()->Unit={
                        Column(horizontalAlignment=Alignment.CenterHorizontally,verticalArrangement=Arrangement.spacedBy(10.dp)){
                            Text(if(voice){if(talking)"对话中" else if(status.optBoolean("waiting"))"等待唤醒" else "语音对话"}else "嗨，我是"+name,fontWeight=FontWeight.Bold,fontSize=25.sp,color=ink)
                            Text(if(voice)status.optString("phase").ifBlank{"点击开始对话"}else "今天想聊点什么？",color=grey,textAlign=TextAlign.Center)
                            if(voice){
                                Button({if(talking)job{call("hangup")}else listen(true)},Modifier.size(66.dp),contentPadding=PaddingValues(0.dp),colors=ButtonDefaults.buttonColors(containerColor=if(talking)Color(0xffdd5776)else violet)){
                                    Text(if(talking)"结束" else "开始",color=Color.White)
                                }
                            }else Row(horizontalArrangement=Arrangement.spacedBy(6.dp)){
                                for(s in listOf("讲个笑话","随便聊聊","讲个故事"))Text(s,Modifier.clip(pill).background(Color.White).clickable{input=s}.padding(10.dp,9.dp),color=ink,fontSize=13.sp)
                            }
                        }
                    }
                    Box(Modifier.weight(1f).fillMaxWidth(),contentAlignment=Alignment.Center){
                        if(wide)Row(Modifier.verticalScroll(rememberScrollState()),verticalAlignment=Alignment.CenterVertically){dog();details()}
                        else Column(Modifier.verticalScroll(rememberScrollState()).padding(12.dp),horizontalAlignment=Alignment.CenterHorizontally){dog();details()}
                    }
                }else LazyColumn(Modifier.weight(1f).fillMaxWidth(),state=list,contentPadding=PaddingValues(16.dp),verticalArrangement=Arrangement.spacedBy(14.dp)){
                    items(messages){Bubble(it.optString("text"),it.optString("role")=="user")}
                    if(pending!=""){item{Bubble(pending,true)};item{Bubble("正在思考…",false)}}
                }
                if(!voice)Row(Modifier.padding(12.dp).background(Color.White,pill).padding(6.dp),verticalAlignment=Alignment.CenterVertically){
                    IconButton({switch(true)}){Icon(Icons.Default.PlayArrow,"语音",tint=violet)}
                    androidx.compose.foundation.text.BasicTextField(value=input,onValueChange={if(it.length<=3000)input=it},modifier=Modifier.weight(1f),maxLines=4,textStyle=androidx.compose.ui.text.TextStyle(color=ink,fontSize=16.sp),decorationBox={if(input=="")Text("说点什么吧…",color=grey);it()})
                    FilledIconButton({
                        if(request!="")job{call("cancel",params("id" to request))}
                        else if(input.isNotBlank()){
                            request=UUID.randomUUID().toString();pending=input.trim();input=""
                            job{
                                try{call("chat",params("text" to pending,"id" to request))}
                                catch(e:Exception){if(input=="")input=pending;throw e}
                                finally{request="";pending="";refresh()}
                            }
                        }
                    }){Icon(if(request=="")Icons.AutoMirrored.Filled.Send else Icons.Default.Close,"发送或停止")}
                }
            }
        }
        if(dialog!="") Dialog(onDismissRequest={dialog=""}){
            Surface(shape=RoundedCornerShape(24.dp)){
                Column(Modifier.padding(18.dp).verticalScroll(rememberScrollState()),verticalArrangement=Arrangement.spacedBy(10.dp)){
                    Text(when(dialog){"fields"->"设置";"chats"->"历史聊天";else->"记忆"},fontWeight=FontWeight.Bold,fontSize=21.sp)
                    when(dialog){
                        "fields"->{
                            Row{
                                TextButton({importer.launch(arrayOf("*/*"))}){Text("导入形象")}
                                TextButton({job{call("reset");revision++}}){Text("恢复小狗")}
                            }
                            Settings(rows){changes->job{
                                val result=call("save",changes) as JSONObject
                                val enabled=result.getJSONObject("voice").getBoolean("startVoice")
                                getSharedPreferences(Bridge.CHANNEL,0).edit().putBoolean("enabled",enabled).apply()
                                if(enabled&&android.os.Build.VERSION.SDK_INT>=33)notifications.launch(Manifest.permission.POST_NOTIFICATIONS)
                                data=result;voice=false;dialog="";notifyUser("已保存设置")
                            }}
                        }
                        "chats"->{
                            if(rows.length()==0)Text("还没有历史聊天")
                            for(row in rows.items())TextButton({job{call("chat-open",params("id" to row.getString("id")));switch(false);refresh();dialog=""}}){Text(row.getString("title"))}
                        }
                        "memory"->{
                            var note by remember{mutableStateOf("")}
                            val notes=data.optJSONArray("memories")?:JSONArray()
                            repeat(notes.length()){i->
                                val old=notes.getString(i)
                                var text by remember(old){mutableStateOf(old)}
                                OutlinedTextField(text,{text=it})
                                Row{
                                    TextButton({job{call("memory-edit",params("old" to old,"text" to text));refresh()}}){Text("保存")}
                                    TextButton({job{call("forget",params("text" to old));refresh()}}){Text("删除")}
                                }
                            }
                            OutlinedTextField(note,{note=it},label={Text("新的记忆")})
                            TextButton({job{call("remember",params("text" to note));note="";refresh()}}){Text("添加记忆")}
                            TextButton({job{
                                val r=call("memory-open") as JSONObject
                                if(r.optBoolean("conflict"))error("文件已有修改，请先核对内容")
                                startActivity(Intent(Intent.ACTION_EDIT).setDataAndType(Bridge.NOTES,"text/plain").addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION))
                            }}){Text("用系统编辑器打开")}
                        }
                    }
                    TextButton({dialog=""}){Text("关闭")}
                }
            }
        }
    }
    @Composable private fun Avatar(revision:Int,mood:String,open:Int,size:Dp){
        val cache=remember(revision){mutableMapOf<String,ImageBitmap>()}
        var image by remember{mutableStateOf<ImageBitmap?>(null)}
        var blink by remember{mutableStateOf(false)}
        LaunchedEffect(size){if(size>60.dp)while(true){delay(4550);blink=true;delay(140);blink=false}}
        LaunchedEffect(revision,mood,open,blink){
            val face=if(blink)"blink" else mood
            val key=face+open
            try{
                image=cache[key]?:run{
                    val b64=(call("avatar",params("mood" to face,"open" to open)) as JSONObject).getString("png")
                    val raw=Base64.decode(b64,Base64.DEFAULT)
                    BitmapFactory.decodeByteArray(raw,0,raw.size).asImageBitmap().also{cache[key]=it}
                }
            }catch(e:Exception){if(e is CancellationException)throw e;notifyUser(e.message?:"形象读取失败")}
        }
        Box(Modifier.size(size)){image?.let{Image(it,"角色",Modifier.fillMaxSize())}}
    }
}
@Composable private fun Bubble(text:String,user:Boolean){
    Box(Modifier.fillMaxWidth(),contentAlignment=if(user)Alignment.CenterEnd else Alignment.CenterStart){
        Text(text,Modifier.widthIn(max=300.dp).background(if(user)violet else Color.White,RoundedCornerShape(18.dp)).padding(14.dp),color=if(user)Color.White else ink)
    }
}
@Composable private fun Settings(rows:JSONArray,save:(JSONObject)->Unit){
    val values=remember(rows){mutableStateMapOf<String,String>().apply{for(f in rows.items())this[f.getString("id")]=f.getString("value")}}
    val clear=remember{mutableStateMapOf<String,Boolean>()}
    for(field in rows.items()){
        val id=field.getString("id")
        val label=if(id=="voice.startVoice")"开机提醒（点通知进入语音）" else field.getString("label")
        val value=values[id]?:""
        val kind=field.getString("kind")
        if(id=="services.chat.url"||id=="services.asr.url"){
            val chat=id=="services.chat.url"
            TextButton({
                for(f in rows.items()){
                    val key=f.getString("id")
                    if(!f.isNull("preset")&&key.startsWith("services.chat.")==chat)values[key]=f.getString("preset")
                }
            }){Text(if(chat)"填入 DeepSeek 对话预设" else "填入硅基流动语音预设")}
        }
        when(kind){
            "bool"->Row(verticalAlignment=Alignment.CenterVertically){Checkbox(value=="true",{values[id]=it.toString()});Text(label)}
            "select"->{
                val options=field.getJSONArray("options")
                var expanded by remember{mutableStateOf(false)}
                val choices=List(options.length()){options.getJSONArray(it)}
                Box{
                    OutlinedButton({expanded=true}){Text(label+" · "+choices.firstOrNull{it.getString(0)==value}?.getString(1))}
                    DropdownMenu(expanded,{expanded=false}){choices.forEach{item->DropdownMenuItem(text={Text(item.getString(1))},onClick={values[id]=item.getString(0);expanded=false})}}
                }
            }
            else->{
                val saved=field.optBoolean("saved")
                OutlinedTextField(value,{values[id]=it},label={Text(label)},placeholder={if(saved)Text("已保存，留空保留")},singleLine=id!="persona",visualTransformation=if(kind=="secret")PasswordVisualTransformation() else VisualTransformation.None)
                if(saved){
                    val key=id.split('.')[1]
                    Row(verticalAlignment=Alignment.CenterVertically){Checkbox(clear[key]==true,{clear[key]=it});Text("移除此密钥")}
                }
            }
        }
    }
    Button({save(JSONObject(values.toMap()).put("removeKeys",JSONObject(clear.toMap())))},Modifier.fillMaxWidth()){Text("保存设置")}
}
