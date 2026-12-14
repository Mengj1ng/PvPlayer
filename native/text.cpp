// PvPlayer, AGPL-3.0-or-later. DirectWrite glyph runs onto a reusable
// GDI-compatible bitmap. One renderer per window thread, no swapchain or GPU sync.
#include <windows.h>
#include <dwrite.h>
#include <wrl/client.h>
#include <cmath>
#include <map>
#include <tuple>
#include <string>
using Microsoft::WRL::ComPtr;
class Text final: public IDWriteTextRenderer {
    ComPtr<IDWriteFactory> factory;
    ComPtr<IDWriteGdiInterop> interop;
    ComPtr<IDWriteBitmapRenderTarget> target;
    ComPtr<IDWriteRenderingParams> params;
    std::map<std::tuple<std::wstring,int,int>,ComPtr<IDWriteTextFormat>> formats;
    COLORREF ink{};
    int width=0,height=0;
public:
    Text(){
        if(FAILED(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED,__uuidof(IDWriteFactory),
                 reinterpret_cast<IUnknown**>(factory.GetAddressOf()))))return;
        // Preserve the shared system font cache after the bootstrap thread exits.
        static const ComPtr<IDWriteFactory> shared = factory;
        factory->GetGdiInterop(&interop);
        factory->CreateRenderingParams(&params);
    }
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** obj) override {
        if(!obj)return E_POINTER;
        if(iid==__uuidof(IUnknown)||iid==__uuidof(IDWritePixelSnapping)||iid==__uuidof(IDWriteTextRenderer)){
            *obj=static_cast<IDWriteTextRenderer*>(this);AddRef();return S_OK;
        }
        *obj=nullptr;return E_NOINTERFACE;
    }
    ULONG STDMETHODCALLTYPE AddRef() override{return 2;}
    ULONG STDMETHODCALLTYPE Release() override{return 1;}
    HRESULT STDMETHODCALLTYPE IsPixelSnappingDisabled(void*,BOOL* v) override{*v=FALSE;return S_OK;}
    HRESULT STDMETHODCALLTYPE GetCurrentTransform(void*,DWRITE_MATRIX* t) override{*t={1,0,0,1,0,0};return S_OK;}
    HRESULT STDMETHODCALLTYPE GetPixelsPerDip(void*,FLOAT* p) override{*p=1;return S_OK;}
    HRESULT STDMETHODCALLTYPE DrawGlyphRun(void*,FLOAT x,FLOAT y,DWRITE_MEASURING_MODE mode,
      const DWRITE_GLYPH_RUN* run,const DWRITE_GLYPH_RUN_DESCRIPTION*,IUnknown*) override {
        return target->DrawGlyphRun(x,std::round(y),mode,run,params.Get(),ink,nullptr);
    }
    HRESULT STDMETHODCALLTYPE DrawInlineObject(void* ctx,FLOAT x,FLOAT y,IDWriteInlineObject* obj,BOOL sideways,BOOL rtl,IUnknown* e) override{
        return obj->Draw(ctx,this,x,y,sideways,rtl,e);
    }
    HRESULT STDMETHODCALLTYPE DrawUnderline(void*,FLOAT,FLOAT,const DWRITE_UNDERLINE*,IUnknown*) override{return S_OK;}
    HRESULT STDMETHODCALLTYPE DrawStrikethrough(void*,FLOAT,FLOAT,const DWRITE_STRIKETHROUGH*,IUnknown*) override{return S_OK;}
    int paint(HDC dc,const RECT& r,const wchar_t* face,const wchar_t* text,int size,int weight,int center,unsigned color){
        const int w=r.right-r.left,h=r.bottom-r.top;
        if(!params||!interop||w<=0||h<=0||w>16384||h>1024||size<1)return false;
        if(center < 3 && (!target||width<w||height<h)){
            target.Reset();width=(w+127)&~127;height=(h+31)&~31;
            if(FAILED(interop->CreateBitmapRenderTarget(dc,width,height,&target)))return false;
            target->SetPixelsPerDip(1);
        }
        if(formats.size()>140) formats.clear();
        auto& fmt=formats[{face,size,weight}];
        if(!fmt){
            if(FAILED(factory->CreateTextFormat(face,nullptr,(DWRITE_FONT_WEIGHT)weight,DWRITE_FONT_STYLE_NORMAL,
                     DWRITE_FONT_STRETCH_NORMAL,size,L"zh-CN",&fmt)))return false;
            fmt->SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            fmt->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            ComPtr<IDWriteInlineObject> ellipsis;
            if(SUCCEEDED(factory->CreateEllipsisTrimmingSign(fmt.Get(),&ellipsis))){
                DWRITE_TRIMMING trim={DWRITE_TRIMMING_GRANULARITY_CHARACTER,0,0};
                fmt->SetTrimming(&trim,ellipsis.Get());
            }
        }
        ComPtr<IDWriteTextLayout> layout;
        if(FAILED(factory->CreateTextLayout(text,lstrlenW(text),fmt.Get(),w,h,&layout)))return false;
        if(center==1)layout->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        if(center==2||center==4) layout->SetWordWrapping(DWRITE_WORD_WRAPPING_CHARACTER);
        if(center>=3){
            DWRITE_TEXT_METRICS metrics{};
            if(FAILED(layout->GetMetrics(&metrics)))return 0;
            return static_cast<int>((center==3?metrics.widthIncludingTrailingWhitespace:metrics.height)+0.999f);
        }
        HDC bg=target->GetMemoryDC();
        if(!BitBlt(bg,0,0,w,h,dc,r.left,r.top,SRCCOPY))return false;
        ink=RGB((color>>16)&255,(color>>8)&255,color&255);
        if(FAILED(layout->Draw(nullptr,this,0,0)))return false;
        return BitBlt(dc,r.left,r.top,w,h,bg,0,0,SRCCOPY);
    }
};
extern "C" __declspec(dllexport) int pv_text_v1(HDC dc,const RECT* r,const wchar_t* face,const wchar_t* text,int size,int weight,int center,unsigned color) noexcept{
    try{thread_local Text renderer;return renderer.paint(dc,*r,face,text,size,weight,center,color);}catch(...){return 0;}
}
