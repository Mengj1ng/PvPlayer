// SPDX-License-Identifier: AGPL-3.0-or-later
// WPF installation artwork. One set of moving cubic strands for every page.
// No storyboard restart, bitmap interpolation or file access on the render path.
using System;
using System.Diagnostics;
using System.Windows;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;

public sealed class PvFlow : FrameworkElement {
    const int Strands = 57;
    const double Tau = 2 * Math.PI;
    readonly Stopwatch clock = new Stopwatch();
    readonly double[,] mix = new double[Strands,4], speed = new double[Strands,4];
    readonly Point[] path = new Point[13];
    readonly Pen[] pens = new Pen[Strands];
    readonly LinearGradientBrush light = new LinearGradientBrush();
    double last, phase, changed;
    TimeSpan vsync = TimeSpan.MinValue;
    int page, previous;
    bool started, live;

    // Play, wave, orbit and completion share 13 control points, in traversal order.
    static readonly double[] playA = {69,202,59,127,88,127,157,163,211,191,302,218,269,267,249,297,154,374,104,352,58,331,79,274,69,202};
    static readonly double[] playB = {118,186,104,134,167,198,190,216,223,242,249,280,207,303,145,337,114,294,102,275,83,246,126,215,118,186};
    static readonly double[] twist = {-18,-15,3,0,-12,16,9,12,28,-12,9,19,-6,1,-24,-26,27,-9,8,-12,-36,15,30,13,-18,-15};
    static readonly double[] wave = {-25,252,18,251,43,271,80,246,118,218,126,194,162,254,198,314,222,300,252,253,282,206,326,236,355,252};
    static readonly double[] check = {63,233,88,245,96,255,112,271,123,282,133,296,139,303,159,270,175,248,194,229,216,207,239,189,266,176};

    public PvFlow() {
        Width = 324; Height = 504;
        IsHitTestVisible = false;
        light.MappingMode = BrushMappingMode.Absolute;
        light.SpreadMethod = GradientSpreadMethod.Reflect;
        string[] colors = {"#B9FCFF","#4BD8FF","#2F84FF","#7668FF","#C891FF","#FFD4E4"};
        for(int j=0;j<colors.Length;j++)
            light.GradientStops.Add(new GradientStop((Color)ColorConverter.ConvertFromString(colors[j]),j/5.0));
        for(int i=0;i<Strands;i++)
            pens[i] = new Pen(light,0.88) { StartLineCap=PenLineCap.Round, EndLineCap=PenLineCap.Round, LineJoin=PenLineJoin.Round };
        Loaded += delegate { clock.Start(); Listen(); };
        Unloaded += delegate { clock.Stop(); CompositionTarget.Rendering -= Tick; };
    }
    void Listen() {
        CompositionTarget.Rendering -= Tick;
        if(live && IsLoaded) CompositionTarget.Rendering += Tick;
    }
    public void Select(int id, bool animate) {
        int next = id==1 ? 1 : id==3 ? 2 : id==4 ? 3 : 0;
        if(started && next==page && live==animate) return;
        previous=page; page=next; changed=clock.Elapsed.TotalSeconds;
        if(!started || !animate) {
            for(int i=0;i<Strands;i++) for(int j=0;j<4;j++) {
                mix[i,j]=j==page ? 1 : 0;
                speed[i,j]=0;
            }
        }
        started=true; live=animate;
        Listen(); InvalidateVisual();
    }
    void Tick(object sender, EventArgs args) {
        // Do not divide higher-refresh displays down to 40-50 Hz by discarding
        // intervals shorter than 14 ms. Render once per distinct WPF timestamp.
        var stamp=((RenderingEventArgs)args).RenderingTime;
        if(stamp==vsync || !IsVisible) return;
        vsync=stamp;
        double now=clock.Elapsed.TotalSeconds, dt=now-last;
        last=now; dt=Math.Min(dt,0.065);
        phase+=dt;
        // Analytic damped spring retains position and velocity on reversal.
        // A passing front starts the far edge 80 ms after the near edge.
        for(int i=0;i<Strands;i++) {
            double u=i/(Strands-1.0);
            double offset=0.080*Math.Pow(page>=previous ? u : 1-u,1.45);
            double step=Math.Min(dt,Math.Max(0,now-changed-offset));
            double omega=Tau/0.5, decay=Math.Exp(-omega*step);
            for(int j=0;j<4;j++) {
                double goal=j==page?1:0, x=mix[i,j]-goal, v=speed[i,j], d=v+omega*x;
                mix[i,j]=goal+(x+d*step)*decay;
                speed[i,j]=(v-omega*d*step)*decay;
            }
        }
        InvalidateVisual();
    }
    protected override void OnRender(DrawingContext dc) {
        double t=phase, breath=Math.Sin(t*1.27);
        light.StartPoint=new Point(110+37*Math.Sin(.91*t),133+15*breath);
        light.EndPoint=new Point(224+53*Math.Cos(.77*t),363+15*Math.Sin(1.4*t));
        for(int i=0;i<Strands;i++) {
            double u=i/(Strands-1.0), s=2*u-1, fold=Math.Sin(u*Math.PI);
            double a=mix[i,0], b=mix[i,1], c=mix[i,2], d=mix[i,3];
            double flow=t*1.75-u*3.2, angle=t*1.7-u*.87;
            double radius=82+21*s+9*Math.Sin(2*t-4*u);
            for(int k=0;k<13;k++){
                int j=k*2;
                double p=(k%12)*Tau/12;
                double px=playA[j]*(1-u)+playB[j]*u+twist[j]*fold;
                double py=playA[j+1]*(1-u)+playB[j+1]*u+twist[j+1]*fold;
                px+=(px-162)*.032*breath+11*Math.Sin(flow+p)+6*Math.Sin(p*2-t*.94);
                py+=(py-252)*.044*breath+10*Math.Cos(flow+p)+6*Math.Cos(p*2+t*1.2);
                // The travelling wave has a moving envelope as well as a moving crest.
                double env=Math.Sin(k*Math.PI/12);
                double wx=wave[j]+env*(s*20+15*Math.Sin(flow+k*.63));
                double wy=wave[j+1]+env*(56*Math.Sin(k*.96-t*2.5+u*3.65)+21*s+21*Math.Cos(k*.43+t*1.5+u*2.2));
                // Tangent handles of a circular cubic, then a travelling radial ripple.
                double q=angle+((k+1)/3)*Math.PI*.5;
                double h=(k%3==1?.55228475:k%3==2?-.55228475:0);
                double r=radius+16*Math.Sin(p*2+u*3+t*2.1);
                double ox=162+r*(Math.Cos(q)-h*Math.Sin(q));
                double oy=252+r*(Math.Sin(q)+h*Math.Cos(q));
                double cx=check[j]+s*8*Math.Sin(k*.40)+3*Math.Cos(p+t*1.3);
                double cy=check[j+1]+s*(14+6*Math.Cos(t*1.65-p))+6*Math.Sin(t*1.7-p-u*3);
                path[k]=new Point(a*px+b*wx+c*ox+d*cx,a*py+b*wy+c*oy+d*cy);
            }
            var g=new StreamGeometry();
            using(var ctx=g.Open()){
                ctx.BeginFigure(path[0],false,false);
                for(int k=1;k<13;k+=3) ctx.BezierTo(path[k],path[k+1],path[k+2],true,true);
            }
            g.Freeze();
            double glow=.5+.5*Math.Cos(u*Tau-t*1.65);
            pens[i].Thickness=.39+.22*s*s+.21*glow*glow;
            dc.DrawGeometry(null,pens[i],g);
        }
    }
}

// DragMove enters a native modal loop. A press on the artwork is not a drag:
// keep the WPF render dispatcher running until the system drag distance is reached.
public sealed class PvWindowInput {
    readonly Window window;
    public bool KeyboardPage { get; set; }
    public PvWindowInput(Window window, UIElement brand, UIElement header) {
        this.window=window;
        window.PreviewKeyDown+=delegate(object sender, KeyEventArgs e) {
            KeyboardPage=e.Key==Key.Return || e.Key==Key.Space;
        };
        window.PreviewMouseDown+=delegate { KeyboardPage=false; };
        Bind(brand);
        Bind(header);
    }
    internal static bool Crossed(Vector delta) {
        return Math.Abs(delta.X)>=SystemParameters.MinimumHorizontalDragDistance ||
               Math.Abs(delta.Y)>=SystemParameters.MinimumVerticalDragDistance;
    }
    void Bind(UIElement surface) {
        Point? origin=null;
        surface.MouseLeftButtonDown+=delegate(object sender, MouseButtonEventArgs e) {
            var point=e.GetPosition(window);
            if(surface.CaptureMouse()) origin=point;
        };
        surface.LostMouseCapture+=delegate { origin=null; };
        surface.MouseLeftButtonUp+=delegate {
            origin=null;
            if(surface.IsMouseCaptured) surface.ReleaseMouseCapture();
        };
        surface.MouseMove+=delegate(object sender, MouseEventArgs e) {
            if(!origin.HasValue || !surface.IsMouseCaptured) return;
            if(e.LeftButton==MouseButtonState.Pressed && !Crossed(e.GetPosition(window)-origin.Value)) return;
            origin=null;
            surface.ReleaseMouseCapture();
            if(Mouse.LeftButton==MouseButtonState.Pressed) window.DragMove();
        };
    }
}

// Small interactions share the system motion policy. Animate only physical
// controls, never the hit-test layout of the page, its text or its buttons.
public static class PvInteractions {
    static void To(Animatable target, DependencyProperty property, double value, int duration) {
        double start=(double)target.GetValue(property);
        target.BeginAnimation(property,null);
        target.SetValue(property,value);
        if(Math.Abs(start-value)<.0001 || !SystemParameters.ClientAreaAnimation) return;
        var curve=new CubicEase { EasingMode=EasingMode.EaseOut };
        var anim=new DoubleAnimation(start,value,TimeSpan.FromMilliseconds(duration)) {
            EasingFunction=curve, FillBehavior=FillBehavior.Stop
        };
        target.BeginAnimation(property,anim,HandoffBehavior.SnapshotAndReplace);
    }
    static void Pressure(ScaleTransform scale,bool pressed,bool small) {
        double goal=pressed ? (small?.90:.97) : 1;
        int time=pressed ? 80:160;
        To(scale,ScaleTransform.ScaleXProperty,goal,time);
        To(scale,ScaleTransform.ScaleYProperty,goal,time);
    }
    public static void Bind(ButtonBase button) {
        button.ApplyTemplate();
        var box=button as CheckBox;
        var target=button.Template.FindName(box==null?"Face":"Box",button) as FrameworkElement;
        if(target==null) return;
        var scale=new ScaleTransform();
        target.RenderTransformOrigin=new Point(.5,.5);
        target.RenderTransform=scale;
        button.PreviewMouseLeftButtonDown+=delegate { Pressure(scale,true,box!=null); };
        button.LostMouseCapture+=delegate { Pressure(scale,false,box!=null); };
        button.PreviewMouseLeftButtonUp+=delegate { Pressure(scale,false,box!=null); };
        button.MouseLeave+=delegate { Pressure(scale,false,box!=null); };
        if(box==null) return;
        var tick=box.Template.FindName("Tick",box) as System.Windows.Shapes.Path;
        if(tick==null) return;
        var glyph=new ScaleTransform();
        tick.RenderTransformOrigin=new Point(.5,.5);
        tick.RenderTransform=glyph;
        RoutedEventHandler toggle=delegate {
            double goal=box.IsChecked==true ? 1:.45;
            To(glyph,ScaleTransform.ScaleXProperty,goal,160);
            To(glyph,ScaleTransform.ScaleYProperty,goal,160);
        };
        box.Checked+=toggle;
        box.Unchecked+=toggle;
        toggle(null,null);
    }
    static void Fade(UIElement item,int delay,bool immediate) {
        item.BeginAnimation(UIElement.OpacityProperty,null);
        item.Opacity=1;
        if(immediate) return;
        var anim=new DoubleAnimation(0,1,TimeSpan.FromMilliseconds(150)) {
            EasingFunction=new CubicEase { EasingMode=EasingMode.EaseOut },
            BeginTime=TimeSpan.FromMilliseconds(delay)
        };
        item.Opacity=0;
        item.BeginAnimation(UIElement.OpacityProperty,anim);
    }
    public static void Reveal(Panel page,bool fast,bool first) {
        int delay=first ? 0:79;
        foreach(FrameworkElement item in page.Children) {
            if(item.Visibility!=Visibility.Visible) continue;
            // One entrance per child. Keep positions and input bounds fixed.
            if(item.Name=="Options" || item.Name=="Includes"){
                int i=0;
                foreach(UIElement row in ((Panel)item).Children){
                    Fade(row,delay+(i==0?30:i==1?65:i==2?87:100),fast);
                    i++;
                }
            } else {
                Fade(item,delay+(item.Name=="Heading"?0:item.Name=="Body"?15:30),fast);
            }
        }
    }
}
