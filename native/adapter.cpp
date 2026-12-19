// SPDX-License-Identifier: GPL-3.0-only
// PvPlayer offscreen host for Shadetail/HDRScopes v1.0.7. One worker per
// player. No Win32 backend, desktop duplication, file capture or network.
#include "locale.h"
#include "layout.h"
#include "util/ShaderCompiler.h"

#undef HR_RET
#define HR_RET(expr) do { if(!HDRCheck((expr), #expr)) return false; } while(0)
namespace {
struct Frame {
    UINT width, height, pitch, depth, transfer, wide;
    UINT w, h;
    int mx, my, buttons, wheel, tx, ty;
    UINT gain,dpi,aa,large,quality,language;
};

float panelRatio[2][2]={};
int expanded=-1, priorLayout=4;
void swapPanels(int i) {
    std::swap(g_set.panelScope[0],g_set.panelScope[i]);
    std::swap(g_set.zoom[0],g_set.zoom[i]);
    std::swap(g_set.panX[0],g_set.panX[i]);
    std::swap(g_set.panY[0],g_set.panY[i]);
}
void expandPanel(int index,int count) {
    if(count>1) {
        priorLayout=count; expanded=index; swapPanels(index);
        g_set.layout=LayoutMode::Single;
    }else{
        if(expanded>=0)swapPanels(expanded);
        g_set.layout=static_cast<LayoutMode>(priorLayout);
        expanded=-1;
    }
}
bool restoredLayout=false;
struct Engine {
    ComPtr<ID3D11Device> dev;
    ComPtr<ID3D11DeviceContext> dc;
    ComPtr<ID3D11Texture2D> raw, linear, target, read;
    ComPtr<ID3D11ShaderResourceView> rawView, view;
    ComPtr<ID3D11UnorderedAccessView> uav;
    ComPtr<ID3D11RenderTargetView> rtv;
    ComPtr<ID3D11ComputeShader> convert;
    ComPtr<ID3D11Buffer> params;
    UINT dpi=1000,aa=0,large=0,quality=0;
    UINT width=0, height=0, depth=0, w=0, h=0, gain=0;
    bool imgui=false;
    ULONGLONG last=0;

    bool init() {
        D3D_FEATURE_LEVEL level=D3D_FEATURE_LEVEL_11_0;
        HR_RET(D3D11CreateDevice(nullptr,D3D_DRIVER_TYPE_HARDWARE,nullptr,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,&level,1,D3D11_SDK_VERSION,&dev,nullptr,&dc));
        convert=shader::MakeCompute(dev.Get(),L"video.hlsl","main");
        if(!convert || !g_blur.Init(dev.Get()) || !g_peaks.Init(dev.Get()) || !g_probe.Init(dev.Get())) return false;
        D3D11_BUFFER_DESC bd{};
        bd.ByteWidth=16; bd.BindFlags=D3D11_BIND_CONSTANT_BUFFER;
        HR_RET(dev->CreateBuffer(&bd,nullptr,&params));
        IMGUI_CHECKVERSION();
        ImGui::CreateContext();
        ImGui::GetIO().IniFilename=nullptr;
        ImGui::GetIO().LogFilename=nullptr;
        if(!ImGui_ImplDX11_Init(dev.Get(),dc.Get())) return false;
        imgui=true;
        ApplyUiScale(1);
        for(auto& p:g_panels) p.Init(dev.Get());
        if(!restoredLayout)g_set.layout=LayoutMode::Quad;
        g_set.checkForUpdates=false;
        g_set.showFps=false;
        g_set.hoverCircleRadius=5;
        g_set.cieGain=.085f; g_set.vectorGain=.07f;
        g_set.lowPass=false;
        g_set.lowPassAmount=.20f;
        g_set.blurExtents=false;
        g_sdrWhiteNits=100;
        return true;
    }
    ~Engine() {
        if(dc) dc->ClearState();
        for(auto& p:g_panels) p=ScopePanel{};
        g_peaks.Shutdown(); g_probe.Shutdown(); g_blur.Shutdown();
        if(imgui) ImGui_ImplDX11_Shutdown();
        if(ImGui::GetCurrentContext()) ImGui::DestroyContext();
        g_set=Settings{};
        g_showControls=false;
    }

    bool source(const Frame& f, const void* pixels) {
        if(width!=f.width || height!=f.height || depth!=f.depth) {
            rawView.Reset(); view.Reset(); uav.Reset(); raw.Reset(); linear.Reset();
            D3D11_TEXTURE2D_DESC d{};
            d.Width=f.width; d.Height=f.height; d.ArraySize=d.MipLevels=d.SampleDesc.Count=1;
            d.Format=f.depth ? DXGI_FORMAT_R16G16B16A16_UNORM : DXGI_FORMAT_R8G8B8A8_UNORM;
            d.BindFlags=D3D11_BIND_SHADER_RESOURCE;
            HR_RET(dev->CreateTexture2D(&d,nullptr,&raw));
            HR_RET(dev->CreateShaderResourceView(raw.Get(),nullptr,&rawView));
            d.Format=DXGI_FORMAT_R16G16B16A16_FLOAT;
            d.BindFlags|=D3D11_BIND_UNORDERED_ACCESS;
            HR_RET(dev->CreateTexture2D(&d,nullptr,&linear));
            HR_RET(dev->CreateShaderResourceView(linear.Get(),nullptr,&view));
            HR_RET(dev->CreateUnorderedAccessView(linear.Get(),nullptr,&uav));
            width=f.width; height=f.height; depth=f.depth;
        }
        dc->UpdateSubresource(raw.Get(),0,nullptr,pixels,f.pitch,0);
        UINT cb[4]={f.transfer,f.wide,width,height};
        dc->UpdateSubresource(params.Get(),0,nullptr,cb,0,0);
        dc->CSSetShader(convert.Get(),nullptr,0);
        dc->CSSetConstantBuffers(0,1,params.GetAddressOf());
        dc->CSSetShaderResources(0,1,rawView.GetAddressOf());
        dc->CSSetUnorderedAccessViews(0,1,uav.GetAddressOf(),nullptr);
        dc->Dispatch((width+7)/8,(height+7)/8,1);
        ID3D11UnorderedAccessView* none=nullptr;
        dc->CSSetUnorderedAccessViews(0,1,&none,nullptr);
        return true;
    }
    bool resize(const Frame& f) {
        if(w==f.w && h==f.h) return true;
        dc->OMSetRenderTargets(0,nullptr,nullptr);
        target.Reset(); read.Reset(); rtv.Reset();
        D3D11_TEXTURE2D_DESC d{};
        d.Width=f.w; d.Height=f.h; d.ArraySize=d.MipLevels=d.SampleDesc.Count=1;
        d.Format=DXGI_FORMAT_B8G8R8A8_UNORM_SRGB;
        d.BindFlags=D3D11_BIND_RENDER_TARGET;
        HR_RET(dev->CreateTexture2D(&d,nullptr,&target));
        HR_RET(dev->CreateRenderTargetView(target.Get(),nullptr,&rtv));
        d.Usage=D3D11_USAGE_STAGING; d.BindFlags=0; d.CPUAccessFlags=D3D11_CPU_ACCESS_READ;
        HR_RET(dev->CreateTexture2D(&d,nullptr,&read));
        w=f.w; h=f.h;
        g_controlsRescale=true;
        return true;
    }
    bool render(const Frame& f, const void* pixels, unsigned char* dst) {
        if(!resize(f) || !source(f,pixels)) return false;
        if(dpi!=f.dpi || large!=f.large || pvLanguage!=f.language){
            pvLanguage=f.language;
            dpi=f.dpi; large=f.large;
            ApplyUiScale(std::clamp(dpi/1000.f,1.f,4.f),large!=0);
            g_controlsRescale=true;
        }
        // Never put nit measurements on a code-value scale for HDR inputs.
        g_set.eightBit = !f.depth;
        g_set.vectorWide = f.wide!=0;
        g_set.displayCode=g_set.autoCode && f.transfer==0 && !f.wide && g_set.sourceBlur<=.05f;
        // Only reset the manual Controls overrides on an actual preset change.
        if(aa!=f.aa){aa=f.aa;g_set.renderSupersample=aa==2?2:1;}
        if(quality!=f.quality){quality=f.quality;g_set.qualityDownsample=quality/100.f;}
        if(gain!=f.gain){
            const float values[]={1,2.8f,.42f};
            float k=values[f.gain]/values[gain];
            g_set.gain*=k; g_set.histoGain*=k; g_set.cieGain*=k; g_set.vectorGain*=k;
            gain=f.gain;
        }
        g_lastCropW=width; g_lastCropH=height;
        auto& io=ImGui::GetIO();
        io.DisplaySize=ImVec2((float)w,(float)h);
        const auto now=GetTickCount64();
        io.DeltaTime=std::clamp((now-last)*.001f,.001f,.10f);
        last=now;
        io.AddMousePosEvent((float)f.mx,(float)f.my);
        for(int i=0;i<3;i++) io.AddMouseButtonEvent(i,(f.buttons&(1<<i))!=0);
        if(f.wheel) io.AddMouseWheelEvent(0,(float)f.wheel/120);
        g_ctrlAlpha=1.f;
        ScopeInput input;
        input.rawSRV=input.srcSRV=view.Get();
        input.codeSRV=rawView.Get();
        input.cropW=input.srcW=width; input.cropH=input.srcH=height;
        input.sdrWhiteNits=g_sdrWhiteNits;
        if(g_set.sourceBlur>.05f) input.srcSRV=g_blur.Apply(view.Get(),width,height,g_set.sourceBlur);
        float peakLRGB[4]={},avgLum=0,uiB=1;
        bool peaksValid=g_set.showHoverReadout && g_peaks.Measure(view.Get(),width,height,0,0,width,height,peakLRGB,avgLum);
        ScopeFrame probe;
        if(f.tx>=0 && f.ty>=0 && f.tx<(int)width && f.ty<(int)height) {
            probe.probeValid=g_probe.Read(view.Get(),width,height,f.tx,f.ty,probe.probeRGB);
            const auto* code = static_cast<const unsigned char*>(pixels)
                + size_t(f.ty)*f.pitch + size_t(f.tx)*(f.depth?8:4);
            for(int i=0;i<3;++i)
                probe.probeCode[i]=f.depth ? (code[2*i]+256*code[2*i+1])/65535.f : code[i]/255.f;
            probe.probeU=(f.tx+.5f)/width;
            probe.probeV=(f.ty+.5f)/height;
        }
        ImGui_ImplDX11_NewFrame(); ImGui::NewFrame();
        UiTipsEnabled()=g_set.showTooltips;
#include "panels.inl"
        ImGui::Render();
        for(int i=0;i<count;++i) if(!g_panels[i].Scope() || !g_panels[i].Scope()->Result()) return false;
        const float clear[4]={.0065f,.008f,.012f,1};
        dc->OMSetRenderTargets(1,rtv.GetAddressOf(),nullptr);
        dc->ClearRenderTargetView(rtv.Get(),clear);
        ImGui_ImplDX11_RenderDrawData(ImGui::GetDrawData());
        dc->CopyResource(read.Get(),target.Get());
        D3D11_MAPPED_SUBRESOURCE map{};
        HR_RET(dc->Map(read.Get(),0,D3D11_MAP_READ,0,&map));
        for(UINT j=0;j<h;j++) memcpy(dst+4*w*j,(const char*)map.pData+map.RowPitch*j,w*4);
        dc->Unmap(read.Get(),0);
        return true;
    }
};
}

// The Rust worker serializes calls and owns the module for the session.
extern "C" __declspec(dllexport) int pv_scopes_v3(const Frame* f,const void* pixels,unsigned char* dst) noexcept {
    static std::unique_ptr<Engine> engine;
    try {
        if(!f){engine.reset(); return 0;}
        if(!engine) {
            engine=std::make_unique<Engine>();
            if(!engine->init()){engine.reset(); return 0;}
        }
        if(engine->render(*f,pixels,dst)) return (int)g_set.layout;
    } catch(...) {}
    engine.reset();
    return 0;
}

// Both views share one scale. A zero scale queries the slider after input.
extern "C" __declspec(dllexport) float pv_vectors_v1(float scale,int full) noexcept {
    if(scale>0.f) {
        g_set.vectorScale=std::clamp(scale,.06f,1.f);
        g_set.vectorFullTargets=full!=0;
    }
    return g_set.vectorScale;
}

// Optional ABI. Rust calls this on the single renderer thread only.
// Fixed point avoids sharing compiler-dependent Settings or floats.
extern "C" __declspec(dllexport) void pv_workspace_v1(int* p,int load) noexcept {
    if(load) {
        if (p[0]!=1 && p[0]!=2 && p[0]!=4) return;
        restoredLayout=true;
        g_set.layout=static_cast<LayoutMode>(p[0]);
        g_set.layoutStacked=p[1]!=0;
        priorLayout=p[22]==2?2:4;expanded=std::clamp(p[23],-1,3);
    }else{
        p[0]=(int)g_set.layout;p[1]=g_set.layoutStacked;
        p[22]=priorLayout;p[23]=expanded;
    }
    for(int i=0;i<4;i++){
        float& split=panelRatio[i/2][i%2];
        if(load){
            g_set.panelScope[i]=static_cast<ScopeType>(std::clamp(p[2+i],0,4));
            g_set.zoom[i]=std::clamp(p[6+i]*.00001f,1.f,64.f);
            const float edge=1.f-1.f/g_set.zoom[i];
            g_set.panX[i]=std::clamp(p[10+i]*.00001f,0.f,edge);
            g_set.panY[i]=std::clamp(p[14+i]*.00001f,0.f,edge);
            split=p[18+i]?std::clamp(p[18+i]*.00001f,.24f,.76f):0.f;
        }else{
            p[2+i]=(int)g_set.panelScope[i];
            p[6+i]=(int)std::round(g_set.zoom[i]*100000.f);
            p[10+i]=(int)std::round(g_set.panX[i]*100000.f);
            p[14+i]=(int)std::round(g_set.panY[i]*100000.f);
            p[18+i]=(int)std::round(split*100000.f);
        }
    }
}
