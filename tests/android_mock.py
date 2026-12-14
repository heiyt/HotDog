"""Two-request loopback fixture for emulator testing with a dummy credential."""
import json
from http.server import BaseHTTPRequestHandler, HTTPServer

class Handler(BaseHTTPRequestHandler):
    def log_message(self,*args): pass
    def do_POST(self):
        payload=json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        if self.path=='/tts':
            assert payload['model']=='FunAudioLLM/CosyVoice2-0.5B'
            assert payload['voice'].endswith(':diana') and payload['response_format']=='mp3'
            style,text=payload['input'].split('<|endofprompt|>')
            assert text and any(word in style for word in ['开心','撒娇','安慰'])
            print('PASS: Android speech preview',style,flush=True)
            # Silent MPEG-1 Layer III frames, 128 kb/s at 44.1 kHz.
            body=(bytes.fromhex('ff fb 90 64')+bytes(413))*20
            self.send_response(200)
            self.send_header('Content-Type','audio/mpeg')
            self.send_header('Content-Length',str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        valid=(self.path=='/chat/completions' and payload['model']=='deepseek-flash'
               and self.headers.get('Authorization')=='Bearer DEMOAndroidOnly')
        messages=payload['messages']
        print('mock request',len(messages),'messages, expected dummy key:',valid,flush=True)
        if not valid:
            self.send_error(401)
            return
        text='连接成功' if len(messages)==1 else '[happy]重启后仍能使用加密保存的测试密钥。'
        body=json.dumps({'choices':[{'message':{'content':text}}]}).encode()
        self.send_response(200)
        self.send_header('Content-Type','application/json')
        self.send_header('Content-Length',str(len(body)))
        self.end_headers()
        self.wfile.write(body)

if __name__=='__main__':
    with HTTPServer(('127.0.0.1',18791),Handler) as server:
        server.timeout=150
        for _ in range(2):server.handle_request()
