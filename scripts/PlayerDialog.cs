// SPDX-License-Identifier: AGPL-3.0-or-later
// Shared WPF companion dialogs. Only the caller decides whether to apply changes.
using System;
using System.Linq;
using System.Windows;
using System.Windows.Media;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Automation;


internal sealed class PlayerDialog {
    readonly Window window;
    readonly DockPanel layout;
    readonly StackPanel actions;
    readonly Brush floor, ink, dim, layer, active, accent, on, hot;
    static Brush ColorOf(string hex) {
        var b=(Brush)new BrushConverter().ConvertFromString("#"+hex);
        b.Freeze();return b;
    }
    PlayerDialog(string title,string body,bool wide) {
        bool dark=Environment.GetEnvironmentVariable("PVPLAYER_UI_THEME")!="light";
        floor=ColorOf(dark?"101216":"F5F7FA");ink=ColorOf(dark?"F4F5FF":"18192A");
        dim=ColorOf(dark?"A6ABC1":"606478");layer=ColorOf(dark?"1B2029":"FFFFFF");
        active=ColorOf(dark?"244467":"DFEBFC");hot=ColorOf(dark?"272F3C":"EDF3FC");
        accent=ColorOf(dark?"91BCF4":"113E76");on=ColorOf(dark?"091D38":"FFFFFF");
        var screen=SystemParameters.WorkArea;
        window=new Window{Title="PvPlayer · "+title,Width=Math.Min(wide?650:432,screen.Width-16),
            Height=Math.Min(wide?544:244,screen.Height-16),Background=floor,Foreground=ink,
            UseLayoutRounding=true,FontFamily=new FontFamily("Microsoft YaHei UI"),FontSize=14,
            WindowStartupLocation=WindowStartupLocation.CenterScreen,WindowStyle=WindowStyle.None,ResizeMode=ResizeMode.NoResize};
        TextOptions.SetTextFormattingMode(window,TextFormattingMode.Display);
        layout=new DockPanel{Margin=new Thickness(20,12,20,16)};
        window.Content=layout;
        var top=new DockPanel{Height=44,Background=floor};
        var x=Button("×",36,delegate{window.Close();});
        AutomationProperties.SetName(x,"关闭");
        x.FontSize=18;x.IsCancel=true;DockPanel.SetDock(x,Dock.Right);top.Children.Add(x);
        var heading=new TextBlock{Text=title,FontWeight=FontWeights.SemiBold,FontSize=18,VerticalAlignment=VerticalAlignment.Center};
        heading.MouseLeftButtonDown+=delegate{window.DragMove();};
        top.Children.Add(heading);Add(top,Dock.Top);
        var detail=new TextBlock{Text=body,Foreground=dim,TextWrapping=TextWrapping.Wrap,Margin=new Thickness(0,6,0,12)};
        if(wide)Add(detail,Dock.Top);
        actions=new StackPanel{Orientation=Orientation.Horizontal,HorizontalAlignment=HorizontalAlignment.Right,Margin=new Thickness(0,12,0,0)};
        Add(actions,Dock.Bottom);
        if(!wide)layout.Children.Add(new ScrollViewer{Content=detail,VerticalScrollBarVisibility=ScrollBarVisibility.Auto});
    }
    void Add(UIElement e,Dock dock){DockPanel.SetDock(e,dock);layout.Children.Add(e);}
    T Style<T>(T control,string text, bool primary) where T:ButtonBase{
        var template=new ControlTemplate(control.GetType());
        var border=new FrameworkElementFactory(typeof(Border));
        border.SetValue(Border.CornerRadiusProperty,new CornerRadius(5));
        border.SetValue(Border.BackgroundProperty,new TemplateBindingExtension(Control.BackgroundProperty));
        var content=new FrameworkElementFactory(typeof(ContentPresenter));
        content.SetValue(FrameworkElement.VerticalAlignmentProperty,VerticalAlignment.Center);
        content.SetValue(FrameworkElement.HorizontalAlignmentProperty,HorizontalAlignment.Center);
        border.AppendChild(content);template.VisualTree=border;
        var hover=new Trigger{Property=UIElement.IsMouseOverProperty,Value=true};
        hover.Setters.Add(new Setter(Control.BackgroundProperty,primary?active:hot));
        hover.Setters.Add(new Setter(Control.ForegroundProperty,ink));template.Triggers.Add(hover);
        if(control is ToggleButton){
            var click=new Trigger{Property=ToggleButton.IsCheckedProperty,Value=true};
            click.Setters.Add(new Setter(Control.BackgroundProperty,active));
            click.Setters.Add(new Setter(Control.ForegroundProperty,accent));
            click.Setters.Add(new Setter(ContentControl.ContentProperty,"✓  "+text));template.Triggers.Add(click);
        }
        var focus=new Trigger{Property=UIElement.IsKeyboardFocusedProperty,Value=true};
        focus.Setters.Add(new Setter(Control.BackgroundProperty,accent));
        focus.Setters.Add(new Setter(Control.ForegroundProperty,on));template.Triggers.Add(focus);
        control.Template=template;control.Background=primary?accent:layer;control.Foreground=primary?on:ink;
        control.Content=text;control.Height=32;control.Margin=new Thickness(3);
        AutomationProperties.SetName(control,text);
        return control;
    }
    Button Button(string label,int width,Action action,bool primary=false){
        var btn=Style(new Button{Width=width},label,primary);
        btn.Click+=delegate{action();};return btn;
    }
    public static void Error(string title,string detail){
        var ui=new PlayerDialog(title,detail,false);
        ui.actions.Children.Add(ui.Button("关闭",92,delegate{ui.window.Close();},true));
        ui.window.ShowDialog();
    }
    public static bool[] Formats(string[] all,bool[] selected,bool verify){
        var ui=new PlayerDialog("文件关联","选择要注册的格式，然后在 Windows 默认应用中确认打开方式。",true);
        var fields=new UniformGrid{Columns=6,VerticalAlignment=VerticalAlignment.Top};
        var cells=all.Select((ext,i)=>ui.Style(new ToggleButton{IsChecked=selected[i]},ext.ToUpperInvariant(),false)).ToArray();
        foreach(var c in cells)fields.Children.Add(c);
        var groups=new WrapPanel{Margin=new Thickness(0,0,0,10)};
        Func<string,bool> audio=ext=>(" wav mp3 flac ogg aac m4a opus mka wma aiff alac ac3 eac3 dts ape aif m4b oga caf wv amr mp2 ").Contains(" "+ext+" ");
        Func<string,bool> image=ext=>ext=="png"||ext=="exr";
        Action<Func<string,bool>,bool> select=(include,on)=>{
            for(int i=0;i<all.Length;i++)if(include(all[i]))cells[i].IsChecked=on;
        };
        groups.Children.Add(ui.Button("视频",72,()=>select(s=>!audio(s)&&!image(s),true)));
        groups.Children.Add(ui.Button("音频",72,()=>select(audio,true)));
        groups.Children.Add(ui.Button("PNG 和 EXR",115,()=>select(image,true)));
        groups.Children.Add(ui.Button("全选",72,()=>select(s=>true,true)));
        groups.Children.Add(ui.Button("清除选择",90,()=>select(s=>true,false)));
        ui.Add(groups,Dock.Top);
        ui.actions.Children.Add(ui.Button("取消",92,()=>ui.window.Close()));
        ui.actions.Children.Add(ui.Button("应用",92,()=>{ui.window.DialogResult=true;},true));
        ui.layout.Children.Add(new ScrollViewer{Content=fields,VerticalScrollBarVisibility=ScrollBarVisibility.Auto});
        if(verify){
            ui.window.Measure(new Size(650,544));ui.window.Arrange(new Rect(0,0,650,544));
            select(image,true);
            for(int i=0;i<all.Length;i++)if(cells[i].IsChecked!=(selected[i]||image(all[i])))throw new InvalidOperationException();
            ui.window.Close();return null;
        }
        if(ui.window.ShowDialog()!=true)return null;
        return cells.Select(c=>c.IsChecked==true).ToArray();
    }
}
