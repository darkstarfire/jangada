// cerca.c: cria e destrói EGLSync em laço, no driver da NVIDIA, e conta os sync_file
// abertos no processo. Serve para mostrar que o padrão de cercas do WebKit, sozinho, não
// vaza (veja docs/DRIVER-NVIDIA.md).
//
//   gcc -O1 -o cerca cerca.c -lEGL -lGLESv2 -lgbm
//   ./cerca MODO VOLTAS          # plataforma surfaceless
//   GBM=1 ./cerca MODO VOLTAS    # plataforma GBM
//
// Modos: 0 cerca de GL; 1 cerca nativa exportada; 2 exportada e reimportada; 3 cerca de GL
// esperada; 4 cerca de GL com espera no servidor; 5 cerca de GL sem glFlush; 6 e 7 alvo
// novo a cada volta (bo GBM -> dma-buf -> EGLImage -> FBO), com cerca nativa (6) ou de GL (7).
#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <GLES2/gl2.h>
#include <GLES2/gl2ext.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <dirent.h>
#include <unistd.h>
#include <fcntl.h>
#include <gbm.h>
static int conta(void){int n=0;DIR*d=opendir("/proc/self/fd");struct dirent*e;char p[64],l[256];
 while((e=readdir(d))){snprintf(p,64,"/proc/self/fd/%s",e->d_name);ssize_t k=readlink(p,l,255);if(k>0){l[k]=0;if(strstr(l,"sync_file"))n++;}}closedir(d);return n;}
int main(int argc,char**argv){
 int modo=argc>1?atoi(argv[1]):0, voltas=argc>2?atoi(argv[2]):100;
 PFNEGLGETPLATFORMDISPLAYEXTPROC gpd=(void*)eglGetProcAddress("eglGetPlatformDisplayEXT");
 EGLDisplay d;
 if(getenv("GBM")){int f=open("/dev/dri/renderD128",O_RDWR);d=gpd(EGL_PLATFORM_GBM_KHR,gbm_create_device(f),NULL);}
 else d=gpd(EGL_PLATFORM_SURFACELESS_MESA,EGL_DEFAULT_DISPLAY,NULL);
 if(!eglInitialize(d,0,0)){puts("init falhou");return 1;}
 printf("%s\n",eglQueryString(d,EGL_VENDOR));
 eglBindAPI(EGL_OPENGL_ES_API);
 EGLint ca[]={EGL_RENDERABLE_TYPE,EGL_OPENGL_ES2_BIT,EGL_NONE};EGLConfig c;EGLint n;eglChooseConfig(d,ca,&c,1,&n);
 EGLint xa[]={EGL_CONTEXT_CLIENT_VERSION,2,EGL_NONE};
 EGLContext x=eglCreateContext(d,n?c:EGL_NO_CONFIG_KHR,EGL_NO_CONTEXT,xa);
 if(!eglMakeCurrent(d,EGL_NO_SURFACE,EGL_NO_SURFACE,x)){puts("current falhou");return 1;}
 PFNEGLDUPNATIVEFENCEFDANDROIDPROC dup=(void*)eglGetProcAddress("eglDupNativeFenceFDANDROID");
 printf("antes: %d\n",conta());
 for(int i=0;i<voltas;i++){
  glClearColor(i%2,0,0,1);glClear(GL_COLOR_BUFFER_BIT);
  if(modo==0){ // EGL_SYNC_FENCE (GLFence::create)
   EGLSync s=eglCreateSync(d,EGL_SYNC_FENCE,NULL);glFlush();eglDestroySync(d,s);
  }else if(modo==1){ // nativa exportada (createExportable + exportFD), fd fechado
   EGLSync s=eglCreateSync(d,EGL_SYNC_NATIVE_FENCE_ANDROID,NULL);glFlush();int fd=dup(d,s);eglDestroySync(d,s);if(fd>=0)close(fd);
  }else if(modo==2){ // nativa exportada e reimportada (importFD), como a cerca de soltura
   EGLSync s=eglCreateSync(d,EGL_SYNC_NATIVE_FENCE_ANDROID,NULL);glFlush();int fd=dup(d,s);eglDestroySync(d,s);
   EGLAttrib a[]={EGL_SYNC_NATIVE_FENCE_FD_ANDROID,fd,EGL_NONE};EGLSync t=eglCreateSync(d,EGL_SYNC_NATIVE_FENCE_ANDROID,a);glFlush();eglWaitSync(d,t,0);eglDestroySync(d,t);
  }else if(modo==4){ // GLFence::create + serverWait (o ladrilho)
   EGLSync s=eglCreateSync(d,EGL_SYNC_FENCE,NULL);glFlush();eglWaitSync(d,s,0);eglDestroySync(d,s);
  }else if(modo==5){ // ladrilho: cerca criada e destruída sem esperar, sem glFlush antes
   EGLSync s=eglCreateSync(d,EGL_SYNC_FENCE,NULL);eglDestroySync(d,s);
  }else if(modo==6||modo==7){ // alvo novo a cada volta: bo GBM -> dma-buf -> EGLImage -> FBO (o SwapChain do WebKit)
   static struct gbm_device*g=0; if(!g){int f=open("/dev/dri/renderD128",O_RDWR);g=gbm_create_device(f);}
   struct gbm_bo*bo=gbm_bo_create(g,640+i%50,480,GBM_FORMAT_XRGB8888,GBM_BO_USE_RENDERING);
   int fd=gbm_bo_get_fd(bo);
   EGLAttrib a[]={EGL_WIDTH,gbm_bo_get_width(bo),EGL_HEIGHT,480,EGL_LINUX_DRM_FOURCC_EXT,GBM_FORMAT_XRGB8888,EGL_DMA_BUF_PLANE0_FD_EXT,fd,EGL_DMA_BUF_PLANE0_OFFSET_EXT,0,EGL_DMA_BUF_PLANE0_PITCH_EXT,gbm_bo_get_stride(bo),
     EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT,(EGLAttrib)(gbm_bo_get_modifier(bo)&0xffffffff),EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT,(EGLAttrib)(gbm_bo_get_modifier(bo)>>32),EGL_NONE};
   EGLImage im=eglCreateImage(d,EGL_NO_CONTEXT,EGL_LINUX_DMA_BUF_EXT,NULL,a);
   gbm_bo_destroy(bo);
   if(im==EGL_NO_IMAGE){printf("imagem falhou na volta %d\n",i);close(fd);break;}
   static PFNGLEGLIMAGETARGETRENDERBUFFERSTORAGEOESPROC rs=0; if(!rs) rs=(void*)eglGetProcAddress("glEGLImageTargetRenderbufferStorageOES");
   GLuint rb,fb;glGenRenderbuffers(1,&rb);glBindRenderbuffer(GL_RENDERBUFFER,rb);rs(GL_RENDERBUFFER,im);
   glGenFramebuffers(1,&fb);glBindFramebuffer(GL_FRAMEBUFFER,fb);glFramebufferRenderbuffer(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_RENDERBUFFER,rb);
   glClear(GL_COLOR_BUFFER_BIT);
   EGLSync s=eglCreateSync(d,modo==6?EGL_SYNC_NATIVE_FENCE_ANDROID:EGL_SYNC_FENCE,NULL);glFlush();
   if(modo==6){int ff=dup(d,s);if(ff>=0)close(ff);} 
   eglDestroySync(d,s);
   glBindFramebuffer(GL_FRAMEBUFFER,0);glDeleteFramebuffers(1,&fb);glDeleteRenderbuffers(1,&rb);eglDestroyImage(d,im);close(fd);
  }else if(modo==3){ // EGL_SYNC_FENCE esperada antes de destruir
   EGLSync s=eglCreateSync(d,EGL_SYNC_FENCE,NULL);glFlush();eglClientWaitSync(d,s,0,EGL_FOREVER);eglDestroySync(d,s);
  }
 }
 glFinish(); printf("depois de %d voltas (modo %d): %d\n",voltas,modo,conta());
 return 0;}
