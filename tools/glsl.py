#!/usr/bin/env python3
"""glsl.py SHADER.frag OUT.png [--size WxH] [--fire AGE STRENGTH SEED] [--time T] [--day D] [--moon A] [--theme r,g,b;...]
Draw one scene shader off screen (EGL surfaceless), print compile errors and the GPU time per frame."""
import argparse,ctypes,sys,time,struct,zlib,re
from ctypes import *
ap=argparse.ArgumentParser(); ap.add_argument('src'); ap.add_argument('out'); ap.add_argument('--size',default='1600x1000'); ap.add_argument('--fire',nargs=3,type=float,default=[-1,0,0.45])
ap.add_argument('--time',type=float,default=40.0); ap.add_argument('--day',type=float,default=.75); ap.add_argument('--moon',type=float,default=.3); ap.add_argument('--energy',type=float,default=0.15)
ap.add_argument('--c1',default='0.98,0.72,0.40'); ap.add_argument('--c2',default='0.10,0.45,1.00'); ap.add_argument('--c3',default='0.10,0.85,0.80'); ap.add_argument('--bg',default='0.030,0.035,0.070'); ap.add_argument('--seed',type=float,default=3.7); ap.add_argument('--bench',type=int,default=30); ap.add_argument('--es',action='store_true'); ap.add_argument('--mask'); ap.add_argument('--side',type=float,default=0.0); ap.add_argument('--plate',nargs=2)
a=ap.parse_args(); W,H=map(int,a.size.split('x'))
egl=CDLL('libEGL.so.1'); gp=egl.eglGetProcAddress; gp.restype=c_void_p; gp.argtypes=[c_char_p]
for f,r in (('eglGetPlatformDisplay',c_void_p),('eglCreateContext',c_void_p)): getattr(egl,f).restype=r
d=egl.eglGetPlatformDisplay(0x31DD,None,None); mj,mn=c_int(),c_int(); assert egl.eglInitialize(c_void_p(d),byref(mj),byref(mn)),'egl init'
egl.eglBindAPI(0x30A0 if a.es else 0x30A2); cfg,n=c_void_p(),c_int(); at=(c_int*5)(0x3040,0x0040 if a.es else 0x0008,0x3033,0x0001,0x3038)
at=(c_int*3)(0x3040,0x0040 if a.es else 0x0008,0x3038); egl.eglChooseConfig(c_void_p(d),at,byref(cfg),1,byref(n))
ca=(c_int*7)(0x3098,3,0x30FB,0 if a.es else 3,0x3038,0,0)
if not a.es: ca=(c_int*7)(0x3098,3,0x30FB,3,0x30FD,1,0x3038)
ctx=egl.eglCreateContext(c_void_p(d),cfg if n.value else None,None,ca); assert ctx,'ctx'; assert egl.eglMakeCurrent(c_void_p(d),None,None,c_void_p(ctx)),'current'
def F(name,res,*args): return CFUNCTYPE(res,*args)(gp(name.encode()))
u=c_uint;i=c_int;f=c_float
cs=F('glCreateShader',u,u);ss=F('glShaderSource',None,u,i,POINTER(c_char_p),c_void_p);cc=F('glCompileShader',None,u);gi=F('glGetShaderiv',None,u,u,POINTER(i));gl=F('glGetShaderInfoLog',None,u,i,c_void_p,c_char_p)
cp=F('glCreateProgram',u);as_=F('glAttachShader',None,u,u);lp=F('glLinkProgram',None,u);up=F('glUseProgram',None,u);lo=F('glGetUniformLocation',i,u,c_char_p)
u1=F('glUniform1f',None,i,f);u2=F('glUniform2f',None,i,f,f);u3=F('glUniform3f',None,i,f,f,f);u4=F('glUniform4f',None,i,f,f,f,f)
hdr='#version 300 es\nprecision highp float;\nprecision highp int;\nprecision highp sampler2D;\n' if a.es else '#version 330 core\n'
U='uniform float u_time;\nuniform vec2 u_res;\nuniform float u_energy;\nuniform float u_spin;\nuniform uvec4 u_own[6];\nuniform vec4 u_ownk;\nuniform vec3 u_c1;\nuniform vec3 u_c2;\nuniform vec3 u_c3;\nuniform vec3 u_bg;\nuniform vec2 u_cursor;\nuniform float u_seed;\nuniform float u_daytime;\nuniform float u_moonage;\nuniform vec4 u_fireball;\nuniform sampler2D u_mask;\nuniform vec2 u_mask_size;\nuniform float u_side;\nout vec4 fragColor;\n'
V=hdr+'void main(){vec2 p=vec2(float((gl_VertexID<<1)&2),float(gl_VertexID&2));gl_Position=vec4(p*2.0-1.0,0.0,1.0);}'
def sh(k,s):
    o=cs(k); b=c_char_p(s.encode()); ss(o,1,byref(b),None); cc(o); ok=i(); gi(o,0x8B81,byref(ok))
    if not ok.value:
        buf=create_string_buffer(8000); gl(o,8000,None,buf); n=(hdr+U).count('\n')
        print('COMPILE ERROR (line numbers of the file itself):'); print(re.sub(r'0:(\d+)',lambda m:'line %d'%(int(m.group(1))-n),buf.value.decode())); sys.exit(1)
    return o
p=cp(); as_(p,sh(0x8B31,V)); as_(p,sh(0x8B30,hdr+U+open(a.src).read())); lp(p); up(p)
gt=F('glGenTextures',None,i,POINTER(u));bt=F('glBindTexture',None,u,u);ti=F('glTexImage2D',None,u,i,i,i,i,i,u,u,c_void_p);tp=F('glTexParameteri',None,u,u,i);gf=F('glGenFramebuffers',None,i,POINTER(u));bf=F('glBindFramebuffer',None,u,u);ft=F('glFramebufferTexture2D',None,u,u,u,u,i)
gv=F('glGenVertexArrays',None,i,POINTER(u));bv=F('glBindVertexArray',None,u);vp=F('glViewport',None,i,i,i,i);da=F('glDrawArrays',None,u,i,i);fin=F('glFinish',None);rp=F('glReadPixels',None,i,i,i,i,u,u,c_void_p)
t=u();gt(1,byref(t));bt(0x0DE1,t);ti(0x0DE1,0,0x8058,W,H,0,0x1908,0x1401,None);tp(0x0DE1,0x2801,0x2601);fb=u();gf(1,byref(fb));bf(0x8D40,fb);ft(0x8D40,0x8CE0,0x0DE1,t,0);v=u();gv(1,byref(v));bv(v);vp(0,0,W,H)
c=lambda s:[float(x) for x in s.split(',')]
L=lambda n:lo(p,n.encode())
u1(L('u_time'),a.time);u2(L('u_res'),W,H);u1(L('u_energy'),a.energy);u3(L('u_c1'),*c(a.c1));u3(L('u_c2'),*c(a.c2));u3(L('u_c3'),*c(a.c3));u3(L('u_bg'),*c(a.bg));u2(L('u_cursor'),.2,.8);u1(L('u_seed'),a.seed);u1(L('u_daytime'),a.day);u1(L('u_moonage'),a.moon);u1(L('u_side'),a.side);u4(L('u_fireball'),a.fire[0],a.fire[1],a.fire[2],1.2)
if a.mask or a.plate:
    if a.plate:
        import subprocess as sp
        q=lambda f,pf: sp.check_output(['ffmpeg','-v','error','-i',f,'-f','rawvideo','-pix_fmt',pf,'-'])
        mw,mh=map(int,sp.check_output(['ffprobe','-v','error','-show_entries','stream=width,height','-of','csv=p=0',a.plate[1]],text=True).strip().split(',')[:2])
        A=q(a.plate[1],'gray'); B=bytearray(q(a.plate[0],'bgra')); B[3::4]=A; src=bytes(B); st=mw*4
    else:
        import cairo
        im=cairo.ImageSurface.create_from_png(a.mask); mw,mh,st=im.get_width(),im.get_height(),im.get_stride(); src=bytes(im.get_data())
    fl=b''.join(src[y*st:y*st+mw*4] for y in range(mh-1,-1,-1))
    mt=u();gt(1,byref(mt));F('glActiveTexture',None,u)(0x84C1);bt(0x0DE1,mt);ti(0x0DE1,0,0x8058,mw,mh,0,0x1908 if a.es else 0x80E1,0x1401,fl)
    F('glGenerateMipmap',None,u)(0x0DE1);tp(0x0DE1,0x2801,0x2703);tp(0x0DE1,0x2800,0x2601);tp(0x0DE1,0x2802,0x812F);tp(0x0DE1,0x2803,0x812F)
    F('glUniform1i',None,i,i)(L('u_mask'),1);u2(L('u_mask_size'),mw,mh)
da(4,0,3);fin();t0=time.time()
for k in range(a.bench): u1(L('u_time'),a.time+k*.033);da(4,0,3);fin()
ms=(time.time()-t0)/max(a.bench,1)*1000;u1(L('u_time'),a.time);da(4,0,3);fin()
b=(c_ubyte*(W*H*4))();rp(0,0,W,H,0x1908,0x1401,b);b=bytes(b)
raw=b''.join(b'\0'+bytes(b[y*W*4:(y+1)*W*4]) for y in range(H-1,-1,-1))
ch=lambda t,dd:struct.pack('>I',len(dd))+t+dd+struct.pack('>I',zlib.crc32(t+dd))
open(a.out,'wb').write(b'\x89PNG\r\n\x1a\n'+ch(b'IHDR',struct.pack('>IIBBBBB',W,H,8,6,0,0,0))+ch(b'IDAT',zlib.compress(raw,3))+ch(b'IEND',b''))
print('OK %dx%d %.2f ms per frame'%(W,H,ms))
