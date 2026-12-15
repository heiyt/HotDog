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

public final class Bridge {
    public static final Uri NOTES=Uri.parse("content://org.animehead.xiaowei.memory/notes")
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
    public static final String CHANNEL="hotdog_voice_login";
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
    static { System.loadLibrary("hotdog_runtime"); }
    public static native byte[] request(Context context,String dir,byte[] body);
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
}
