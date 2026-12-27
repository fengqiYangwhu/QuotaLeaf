using System;
using System.Windows.Forms;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Diagnostics;
using System.IO;
using System.Threading.Tasks;

class Leaf:Form {
 Account[] rows={new Account("加载中"),new Account("加载中"),new Account("加载中")};
 string[] names={"Codex 01","Codex 02","Antigravity"};
 string[] colors={"68E2BB","ACACFF","82CFFF"};
 string stamp=""; bool busy;
 Timer timer=new Timer{Interval=60000};
 int ticks;
 string pos=Path.Combine(Sources.Root,"position");
 static Color C(string s){return ColorTranslator.FromHtml("#"+s);}
 public Leaf(){
  Text="QuotaLeaf"; FormBorderStyle=FormBorderStyle.None; DoubleBuffered=true;
  ClientSize=new Size(356,264);BackColor=C("151922");TopMost=true;
  StartPosition=FormStartPosition.Manual;
  var area=Screen.PrimaryScreen.WorkingArea;
  Location=new Point(area.Right-Width-26,area.Bottom-Height-26);
  try{
   string[] xy=File.ReadAllText(pos).Split(',');
   var target=new Rectangle(int.Parse(xy[0]),int.Parse(xy[1]),Width,Height);
   foreach(var screen in Screen.AllScreens)if(screen.WorkingArea.Contains(target))Location=target.Location;
  }catch{}
  using(var path=new GraphicsPath()){
   int d=32;
   path.AddArc(0,0,d,d,180,90);path.AddArc(Width-d,0,d,d,270,90);
   path.AddArc(Width-d,Height-d,d,d,0,90);path.AddArc(0,Height-d,d,d,90,90);
   path.CloseFigure();Region=new Region(path);
  }
  var menu=new ContextMenuStrip();
  menu.Items.Add("立即刷新",null,(s,e)=>UpdateAll());
  for(int j=0;j<2;j++){
   int i=j;
   menu.Items.Add("登录 "+names[i],null,async(s,e)=>{
    try{
     using(var p=Process.Start(Sources.Start(i,true))){
      await Task.Run(()=>p.WaitForExit());
      if(p.ExitCode!=0)MessageBox.Show("登录未完成");else UpdateAll();
     }
    }catch{MessageBox.Show("请安装官方 Codex CLI，并将 codex.exe 加入 PATH。");}
   });
  }
  var pin=new ToolStripMenuItem("窗口置顶"){Checked=true,CheckOnClick=true};
  pin.CheckedChanged+=(s,e)=>TopMost=pin.Checked;menu.Items.Add(pin);
  menu.Items.Add("退出",null,(s,e)=>Close());ContextMenuStrip=menu;
  Point anchor=Point.Empty;
  MouseDown+=(s,e)=>{anchor=e.Location;if(e.Button==MouseButtons.Left&&e.X>314&&e.Y<40)UpdateAll();};
  MouseMove+=(s,e)=>{if(e.Button==MouseButtons.Left)Location=new Point(Left+e.X-anchor.X,Top+e.Y-anchor.Y);};
  MouseUp+=(s,e)=>{try{Directory.CreateDirectory(Sources.Root);File.WriteAllText(pos,Left+","+Top);}catch{}};
  timer.Tick+=(s,e)=>{Invalidate();if(++ticks>=5)UpdateAll();};
  if(Environment.GetCommandLineArgs().Length==1)Shown+=(s,e)=>{timer.Start();UpdateAll();};
 }
 async void UpdateAll(){
  if(busy)return;
  busy=true;ticks=0;stamp="读取中";Invalidate();
  rows[2]=await Task.Run(()=>Sources.Agy());
  for(int i=0;i<2;i++){rows[i]=await Task.Run(()=>Sources.Codex(i));Invalidate();}
  stamp=DateTime.Now.ToString("HH:mm");busy=false;Invalidate();
 }
 static void LabelAt(Graphics g,string text,int x,int y,int size,string color,bool bold=false){
  using(var font=new Font("Segoe UI",size,bold?FontStyle.Bold:FontStyle.Regular,GraphicsUnit.Pixel))
  using(var brush=new SolidBrush(C(color)))g.DrawString(text,font,brush,x,y);
 }
 static void Bar(Graphics g,Meter m,int x,int y,string title,string color){
  LabelAt(g,title,x,y,11,"99A6B9",true);
  bool valid=m!=null&&(m.Reset.Year<2000||m.Reset>DateTime.UtcNow);
  string tone=valid&&m.Left<15?"FF997F":color;
  LabelAt(g,valid?m.Left.ToString("0")+"%":"—",x+26,y-3,15,valid?tone:"728095",true);
  using(var brush=new SolidBrush(C("303947")))g.FillRectangle(brush,x,y+21,94,4);
  if(valid)using(var brush=new SolidBrush(C(tone)))g.FillRectangle(brush,x,y+21,(float)(94*m.Left/100),4);
  LabelAt(g,m==null?"—":m.Time(),x,y+28,11,"B0BDCF");
 }
 protected override void OnPaint(PaintEventArgs e){
  Graphics g=e.Graphics;g.SmoothingMode=SmoothingMode.AntiAlias;
  g.TextRenderingHint=System.Drawing.Text.TextRenderingHint.AntiAliasGridFit;
  using(var pen=new Pen(C("68E2BB"),3)){
   g.DrawArc(pen,18,15,14,14,35,275);g.DrawLine(pen,26,22,34,14);
  }
  LabelAt(g,"QuotaLeaf",40,10,17,"F3F7FF",true);
  LabelAt(g,"剩余  /  重置",143,14,11,"9EADBF");LabelAt(g,stamp,265,13,12,"AEBBCD");
  LabelAt(g,"↻",318,7,20,"68E2BB");
  for(int i=0;i<3;i++){
   int y=45+i*72;
   Account a=rows[i];
   using(var pen=new Pen(C("2B3240")))g.DrawLine(pen,17,y,339,y);
   LabelAt(g,names[i],15,y+14,14,colors[i],true);
   LabelAt(g,a.Status==""?"OpenAI":a.Status,15,y+37,11,"A0AEC2");
   Bar(g,a.Short,129,y+12,"5H",colors[i]);Bar(g,a.Week,242,y+12,"7D",colors[i]);
  }
 }
 [STAThread] static void Main(string[] args){
  Application.EnableVisualStyles();
  using(var app=new Leaf()){
   if(args.Length==0){Application.Run(app);return;}
   if(args[0]!="--check")return;
   var a=Sources.Limits(Sources.Json(@"{""primary"":{""usedPercent"":18,""resetsAt"":2000000000,""windowDurationMins"":300},""secondary"":{""usedPercent"":45,""resetsAt"":2000000000,""windowDurationMins"":10080}}"));
   if(a.Short.Left!=82||a.Week.Left!=55)Environment.Exit(2);
   var ag=Sources.Agy();
   var now=DateTime.UtcNow;
   for(int i=0;i<3;i++)app.rows[i]=new Account(i==2?"缓存 09:40":""){Short=new Meter(new[]{18,69,5}[i],now.AddMinutes(145+i*37)),Week=new Meter(new[]{45,12,70}[i],now.AddHours(87-i*20))};
   app.stamp="09:42";
   using(var bmp=new Bitmap(app.Width,app.Height)){
    app.DrawToBitmap(bmp,app.ClientRectangle);bmp.Save("preview.png",System.Drawing.Imaging.ImageFormat.Png);
   }
   app.Shown+=(s,e)=>{
    var p=Process.GetCurrentProcess();
    var start=p.TotalProcessorTime;
    var stop=new Timer{Interval=15000};
    stop.Tick+=(sender,evt)=>{
     p.Refresh();
     File.WriteAllText("bin/check.txt","AG cache: "+(ag.Short!=null&&ag.Week!=null)+"; working set MiB "+p.WorkingSet64/1048576.0+"; CPU ms / 15s "+(p.TotalProcessorTime-start).TotalMilliseconds);
     app.Close();
    };stop.Start();
   };
   Application.Run(app);
  }
 }
}

