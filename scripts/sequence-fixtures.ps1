# Render flat color references, alpha and non-linear ramps without an AE dependency.
param([string]$Ffmpeg='ffmpeg',[string]$Out="$PSScriptRoot/../samples/sequence")
$ErrorActionPreference='Stop'
New-Item -ItemType Directory -Force $Out|Out-Null
foreach($type in 'half','float','png16','png8'){
    $ext=if($type.StartsWith('png')){'png'}else{'exr'}
    $path=Join-Path $Out "渲染, shot.$type.1001.$ext"
    if(Test-Path -LiteralPath $path){throw "Exists $path"}
    # Linear .18 grey, 50% matte and a frame-varying highlight.
    if($ext -eq 'exr'){
        $level="if(lt(X,W/3),0,if(lt(X,2*W/3),0.09,if(lt(Y,H/2),0.18,0.5+N/24)))"
        $vf="format=gbrapf32le,geq=r='$level':g='$level':b='$level':a='if(lt(X,W/3),0,if(lt(X,2*W/3),0.5,1))'"
        $options=@('-c:v','exr','-format',$type,'-compression','zip16')
    }else{
        $vf="format=gbrap16le,geq=r='30235':g='30235':b='30235':a='if(lt(X,W/3),0,if(lt(X,2*W/3),32768,65535))'"
        $options=@('-c:v','png','-pix_fmt',$(if($type -eq 'png16'){'rgba64be'}else{'rgba'}))
    }
    & $Ffmpeg -nostdin -loglevel error -n -f lavfi -i "nullsrc=s=384x216:r=24" -vf $vf -frames:v 24 @options -start_number 1001 "$Out/渲染, shot.$type.%04d.$ext"
    if($LASTEXITCODE){throw $type}
}
