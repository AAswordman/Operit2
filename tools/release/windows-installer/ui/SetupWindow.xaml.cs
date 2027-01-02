using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Threading;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using WinForms = System.Windows.Forms;

namespace Operit.Installer
{
    public partial class SetupWindow : Window
    {
        private readonly ManualResetEvent start;
        private readonly bool installed;
        private readonly SetupDiagnostics diagnostics;
        private bool running;
        private bool finished;
        private bool succeeded;
        private bool finalizing;
        private double progressTarget;
        private const string CloseHint = "请先保存工作，继续后将关闭此位置的 Operit2。";
        private const string CleanupHint = "勾选后将删除聊天、设置、插件、工作区和密钥，影响本机共享数据的其他副本。\n";
        public bool CancelRequested { get; private set; }
        public string InstallFolder { get; private set; }
        public SetupOperation Operation { get; private set; }
        public CleanupPlan DataCleanupPlan { get; private set; }
        public bool DeleteData { get; private set; }

        /// <summary>Creates the custom install, maintenance, or uninstall screen.</summary>
        public SetupWindow(string version, string folder, SetupOperation operation, bool installed, ManualResetEvent start,
            SetupDiagnostics diagnostics)
        {
            InitializeComponent();
            MaxHeight = SystemParameters.WorkArea.Height;
            Loaded += (sender, args) => RevealContent();
            this.start = start;
            this.installed = installed;
            this.diagnostics = diagnostics;
            InstallFolder = folder;
            LocationText.Text = folder;
            VersionText.Text = version;
            Operation = operation;
            MsiLogButton.IsEnabled = !string.IsNullOrWhiteSpace(diagnostics.MsiLogPath);
            if (operation == SetupOperation.Update)
            {
                Heading.Text = "准备更新";
                Description.Text = "将保留聊天记录、设置、插件和工作区。";
                MainButton.Content = "更新应用";
                SecondaryButton.Content = "取消";
                ChangeLocationButton.Visibility = Visibility.Collapsed;
            }
            else if (operation == SetupOperation.Repair || operation == SetupOperation.Remove)
            {
                bool removing = operation == SetupOperation.Remove;
                Heading.Text = removing ? "卸载应用" : "管理应用";
                Description.Text = removing ? "移除应用，保留你的聊天记录和个人设置。"
                    : installed ? "修复应用文件，或从电脑中移除应用。" : "已安装相同版本，可修复应用文件。";
                MainButton.Content = removing ? "确认卸载" : "修复应用";
                SecondaryButton.Content = removing ? "取消" : installed ? "卸载应用" : "取消";
                ChangeLocationButton.Visibility = Visibility.Collapsed;
                if (removing) InstallHint.Text = CleanupHint;
                DeleteUserData.Visibility = removing ? Visibility.Visible : Visibility.Collapsed;
                CleanupDetailsButton.Visibility = removing ? Visibility.Visible : Visibility.Collapsed;
            }
            InstallHint.Text += CloseHint;
        }

        /// <summary>Launches from the user's desktop so Operit2 and its terminals do not inherit MSI RedirectionGuard.</summary>
        private void OpenInstalledApplication()
        {
            const int SWC_DESKTOP = 8, SWFO_NEEDDISPATCH = 1;
            object location = 0, root = null;
            dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("Shell.Application", true));
            dynamic desktop = shell.Windows().FindWindowSW(ref location, ref root, SWC_DESKTOP, out int hwnd, SWFO_NEEDDISPATCH);
            if (desktop == null)
                throw new InvalidOperationException("找不到当前用户的 Windows 桌面。");
            desktop.Document.Application.ShellExecute(Path.Combine(InstallFolder, "operit2.exe"), "", InstallFolder, "open", 1);
        }

        /// <summary>Starts an MSI operation or opens the successfully installed application.</summary>
        private void PrimaryAction(object sender, RoutedEventArgs e)
        {
            if (finished)
            {
                if (!succeeded && (!CancelRequested || diagnostics.HasErrors))
                {
                    CopyDetails(sender, e);
                    return;
                }
                if (succeeded && Operation != SetupOperation.Remove)
                {
                    try { OpenInstalledApplication(); }
                    catch (Exception error)
                    {
                        diagnostics.Write("Launch", error.ToString());
                        MessageBox.Show(this, "安装已完成，但无法打开 Operit2。\n" + error.Message,
                            "无法打开 Operit2", MessageBoxButton.OK, MessageBoxImage.Warning);
                        return;
                    }
                }
                Close();
                return;
            }
            try
            {
                if (!Path.IsPathRooted(LocationText.Text))
                    throw new ArgumentException("请输入完整的安装路径，例如 D:\\Apps\\Operit2。");
                InstallFolder = Path.GetFullPath(LocationText.Text);
                if (InstallFolder.TrimEnd('\\').Length < 4)
                    throw new ArgumentException("请选择一个应用文件夹，不要直接安装到磁盘根目录。");
                DeleteData = Operation == SetupOperation.Remove && DeleteUserData.IsChecked == true;
                if (DeleteData)
                {
                    var cleanup = new UserDataCleanup(InstallFolder);
                    DataCleanupPlan = cleanup.CreatePlan();
                    if (MessageBox.Show(this, DataCleanupPlan.Describe(), "确认永久删除本机用户数据",
                        MessageBoxButton.YesNo, MessageBoxImage.Warning, MessageBoxResult.No) != MessageBoxResult.Yes) return;
                }
            }
            catch (Exception error)
            {
                Description.Text = error.Message;
                return;
            }
            running = true;
            LocationPanel.Visibility = Visibility.Collapsed;
            ProgressPanel.Visibility = Visibility.Visible;
            Heading.Text = Operation == SetupOperation.Remove ? "正在卸载"
                : Operation == SetupOperation.Update ? "正在更新"
                : Operation == SetupOperation.Repair ? "正在修复" : "正在安装";
            Description.Visibility = Visibility.Collapsed;
            ChangeLocationButton.Visibility = Visibility.Collapsed;
            if (SystemParameters.ClientAreaAnimation)
                BeginAnimation(PhaseProperty, new DoubleAnimation(0, 1, TimeSpan.FromSeconds(9))
                    { RepeatBehavior = RepeatBehavior.Forever });
            MainButton.IsEnabled = false;
            RevealContent();

            SecondaryButton.Content = "取消";
            start.Set();
        }

        /// <summary>Selects uninstall from the maintenance screen or closes the wizard.</summary>
        private void SecondaryAction(object sender, RoutedEventArgs e)
        {
            if (!running && !finished && installed && Operation == SetupOperation.Repair)
            {
                Operation = SetupOperation.Remove;
                RevealContent();
                Heading.Text = "卸载应用";
                Description.Text = "移除应用，保留你的聊天记录和个人设置。";
                MainButton.Content = "确认卸载";
                SecondaryButton.Content = "取消";
                DeleteUserData.Visibility = Visibility.Visible;
                CleanupDetailsButton.Visibility = Visibility.Visible;
                InstallHint.Text = CleanupHint + CloseHint;
                return;
            }
            Close();
        }

        /// <summary>Explains the shared data scope when permanent removal is selected.</summary>
        private void CleanupChoiceChanged(object sender, RoutedEventArgs args)
        {
            Description.Text = DeleteUserData.IsChecked == true
                ? "移除应用，并永久清理本机共用的用户数据。" : "移除应用，保留你的聊天记录和个人设置。";
        }

        /// <summary>Displays configured roots without changing or deleting any data.</summary>
        private void ShowCleanupDetails(object sender, RoutedEventArgs args)
        {
            try { MessageBox.Show(this, new UserDataCleanup(InstallFolder).CreatePlan().Describe(), "用户数据清理范围"); }
            catch (Exception error) { MessageBox.Show(this, error.Message, "无法确定清理范围"); }
        }

        /// <summary>Turns an in-progress close into an MSI cancellation request.</summary>
        private void OnClosing(object sender, CancelEventArgs e)
        {
            if (!running) return;
            e.Cancel = true;
            if (finalizing) return;
            CancelRequested = true;
            ProgressText.Text = "正在取消，请稍候…";
            SecondaryButton.IsEnabled = false;
            CloseButton.IsEnabled = false;
        }

        /// <summary>Disables cancellation while completing work after the MSI transaction has committed.</summary>
        public void BeginFinalization()
        {
            finalizing = true;
            SecondaryButton.IsEnabled = false;
            CloseButton.IsEnabled = false;
            SecondaryButton.Content = "正在完成…";
        }

        /// <summary>Opens the system folder picker so the install directory is chosen, not typed.</summary>
        private void EditLocation(object sender, RoutedEventArgs e)
        {
            if (Operation != SetupOperation.Install) return;
            using (var dialog = new WinForms.FolderBrowserDialog
            {
                Description = "选择 Operit2 的安装文件夹",
                SelectedPath = LocationText.Text
            })
            {
                if (dialog.ShowDialog(new WindowOwner(this)) == WinForms.DialogResult.OK)
                    LocationText.Text = dialog.SelectedPath;
            }
        }

        /// <summary>Adapts the WPF window handle so the folder picker stays modal to it.</summary>
        private sealed class WindowOwner : WinForms.IWin32Window
        {
            private readonly IntPtr handle;
            public WindowOwner(Window window) { handle = new WindowInteropHelper(window).Handle; }
            public IntPtr Handle => handle;
        }

        /// <summary>Moves the frameless window using the custom title bar.</summary>
        private void DragTitleBar(object sender, MouseButtonEventArgs e)
        {
            if (e.ChangedButton == MouseButton.Left) DragMove();
        }

        /// <summary>Minimizes the custom window without showing a native title bar.</summary>
        private void Minimize(object sender, RoutedEventArgs e) { WindowState = WindowState.Minimized; }

        /// <summary>Routes the custom close button through cancellation handling.</summary>
        private void RequestClose(object sender, RoutedEventArgs e) { Close(); }

        /// <summary>Collapses the primary action in place so the adjacent button follows its edge.</summary>
        private void AnimateActions()
        {
            double width = running ? 0 : 152;
            bool entering = MainButton.Visibility == Visibility.Collapsed;
            double from = entering ? 0 : MainButton.ActualWidth;
            MainButton.Visibility = Visibility.Visible;
            MainButton.Width = width;
            if (!SystemParameters.ClientAreaAnimation)
            {
                if (running) MainButton.Visibility = Visibility.Collapsed;
                return;
            }
            var duration = TimeSpan.FromMilliseconds(running ? 360 : 470);
            var resize = new DoubleAnimation(from, width, duration)
            {
                FillBehavior = FillBehavior.Stop,
                EasingFunction = running ? (IEasingFunction)new CubicEase { EasingMode = EasingMode.EaseInOut }
                    : new BackEase { EasingMode = EasingMode.EaseOut, Amplitude = 0.45 }
            };
            if (running) resize.Completed += (sender, args) =>
            {
                if (running) MainButton.Visibility = Visibility.Collapsed;
            };
            MainButton.BeginAnimation(WidthProperty, resize);
            MainButton.ApplyTemplate();
            var label = (ContentPresenter)MainButton.Template.FindName("Label", MainButton);
            label.BeginAnimation(OpacityProperty, new DoubleAnimationUsingKeyFrames
            {
                KeyFrames =
                {
                    new LinearDoubleKeyFrame(running ? 1 : 0, TimeSpan.Zero),
                    new LinearDoubleKeyFrame(0, TimeSpan.FromMilliseconds(90)),
                    new LinearDoubleKeyFrame(running ? 0 : 1, TimeSpan.FromMilliseconds(240))
                }
            });
            MainButton.BeginAnimation(OpacityProperty, new DoubleAnimation(running ? 1 : 0, running ? 0 : 1, duration)
                { FillBehavior = FillBehavior.Stop });
        }

        /// <summary>Moves the title, content and action row into the next composition.</summary>
        private void RevealContent()
        {
            double target = succeeded ? 2 : LocationPanel.Visibility == Visibility.Visible ? 0 : 1;
            AnimateActions();
            if (!SystemParameters.ClientAreaAnimation)
            {
                SetValue(StageProperty, target);
                return;
            }
            var duration = TimeSpan.FromMilliseconds(360);
            var easing = new CubicEase { EasingMode = EasingMode.EaseOut };
            BeginAnimation(StageProperty, new DoubleAnimation(target, TimeSpan.FromMilliseconds(580))
                { EasingFunction = new CubicEase { EasingMode = EasingMode.EaseInOut } });
            FooterSlide.BeginAnimation(TranslateTransform.YProperty, new DoubleAnimation(16, 0, duration)
                { EasingFunction = easing, FillBehavior = FillBehavior.Stop });
            Slide.BeginAnimation(TranslateTransform.YProperty, new DoubleAnimation(10, 0, duration)
                { EasingFunction = easing, FillBehavior = FillBehavior.Stop });
            ContentPanel.BeginAnimation(OpacityProperty, new DoubleAnimation(0, 1, duration)
                { EasingFunction = easing, FillBehavior = FillBehavior.Stop });
        }

        private static readonly DependencyProperty PhaseProperty = DependencyProperty.Register(
            "Phase", typeof(double), typeof(SetupWindow), new PropertyMetadata(0.0, OnPhaseChanged));

        private static readonly DependencyProperty StageProperty = DependencyProperty.Register(
            "Stage", typeof(double), typeof(SetupWindow), new PropertyMetadata(0.0, OnPhaseChanged));

        /// <summary>Combines page transitions and MSI progress without advancing the reported percentage.</summary>
        private static void OnPhaseChanged(DependencyObject sender, DependencyPropertyChangedEventArgs args)
        {
            var window = (SetupWindow)sender;
            window.DrawFolder();
            if (window.ProgressPanel.IsVisible && args.Property == PhaseProperty)
                window.DrawWave(4 * (double)args.NewValue);
        }

        /// <summary>Files slide behind the pocket as work advances. The receipt rises only on success.</summary>
        private void DrawFolder()
        {
            double stage = (double)GetValue(StageProperty);
            double complete = Math.Max(0, stage - 1);
            double active = Math.Min(stage, 2 - stage);
            double fraction = Progress.Value / 100;
            double lift = Math.Sin((double)GetValue(PhaseProperty) * 4 * Math.PI) * active * (1 - fraction);
            double filed = active * (0.1 + 0.9 * fraction);
            BackShift.Y = 122 * Math.Min(1, 1.55 * filed + complete) - 4 * lift;
            BackTilt.Angle = -13 * (1 - Math.Min(1, filed + complete));
            SheetTilt.Angle = 9 * (1 - filed - complete) + 2 * lift;
            SheetShift.Y = 151 * filed + 5 * lift;
            SheetShift.X = -18 * (filed + complete);
            Print.Opacity = Math.Max(0, 1 - complete * 4);
            Check.StrokeDashOffset = 11 * Math.Min(1, (1 - complete) * 1.7);
            PaperColor.Color = Color.FromRgb((byte)(197 - 15 * complete), (byte)(217 + 18 * complete),
                (byte)(255 - 35 * complete));
            LiningColor.Color = Color.FromRgb((byte)(59 - 5 * complete), (byte)(81 + 15 * complete),
                (byte)(128 - 29 * complete));
            PocketColor.Color = Color.FromRgb(37, (byte)(51 + 15 * complete), (byte)(77 - 9 * complete));
            PathShift.Y = -18 * active;
            TrackScale.ScaleX = Math.Min(1, stage * 1.5);
        }

        /// <summary>Initializes the wave after the progress track has been measured.</summary>
        private void ProgressResized(object sender, SizeChangedEventArgs e)
        {
            DrawWave(4 * (double)GetValue(PhaseProperty));
        }

        /// <summary>Moves the wave within the reported extent, sweeping only while MSI is preparing.</summary>
        private void DrawWave(double phase)
        {
            double width = Progress.ActualWidth;
            double start = 2;
            double end = width * Progress.Value / 100;
            if (progressTarget == 0)
            {
                double center = width * (0.5 - 0.36 * Math.Cos(phase * 2 * Math.PI));
                start = Math.Max(2, center - width * 0.14);
                end = center + width * 0.14;
            }
            var wave = new StreamGeometry();
            using (var pen = wave.Open())
            {
                for (double x = start; x < end + 1; x += 1)
                {
                    double y = 8 + 3 * Math.Sin(2 * Math.PI * (x / 32 - 3 * phase));
                    var point = new Point(Math.Min(x, end), y);
                    if (x == start) pen.BeginFigure(point, false, false);
                    else pen.LineTo(point, true, true);
                }
            }
            wave.Freeze();
            Wave.Data = wave;
        }

        /// <summary>Stops progress animations when the operation leaves the progress page.</summary>
        private void StopActivity()
        {
            ProgressPanel.Visibility = Visibility.Collapsed;
            PercentText.Text = string.Empty;
            double phase = (double)GetValue(PhaseProperty);
            SetValue(PhaseProperty, phase);
            BeginAnimation(PhaseProperty, null);
            Progress.BeginAnimation(ProgressBar.ValueProperty, null);
        }

        /// <summary>Keeps the label aligned with the animated bar, leaving preparation unnumbered.</summary>
        private void ProgressChanged(object sender, RoutedPropertyChangedEventArgs<double> e)
        {
            if (ProgressPanel.Visibility != Visibility.Visible) return;
            double phase = (double)GetValue(PhaseProperty);
            DrawFolder();
            DrawWave(4 * phase);
            int percent = (int)Math.Round(e.NewValue);
            PercentText.Text = percent > 0 ? percent + "%" : string.Empty;
        }

        /// <summary>Interpolates distinct MSI updates from the current on-screen value.</summary>
        public void ReportProgress(double value, string action)
        {
            double target = Math.Max(0, Math.Min(99, value));
            if (target != progressTarget && ProgressPanel.Visibility == Visibility.Visible)
            {
                progressTarget = target;
                double current = Progress.Value;
                Progress.Value = target;
                if (SystemParameters.ClientAreaAnimation)
                    Progress.BeginAnimation(ProgressBar.ValueProperty, new DoubleAnimation(current, target,
                        TimeSpan.FromMilliseconds(220)) { EasingFunction = new QuadraticEase
                        { EasingMode = EasingMode.EaseOut }, FillBehavior = FillBehavior.Stop });
            }
            if (action != null && !CancelRequested) ProgressText.Text = action;
            if (diagnostics.LoggingError != null)
            {
                Description.Visibility = Visibility.Visible;
                Description.Text = diagnostics.LoggingError;
                CopyDetailsButton.Visibility = Visibility.Visible;
            }
        }

        /// <summary>Shows errors immediately while leaving Windows Installer time to stop or roll back.</summary>
        public void ShowFailure()
        {
            ExpandDiagnostics();
            RevealContent();
            Description.Visibility = Visibility.Visible;
            Description.Text = "正在停止安装，请稍候…";
        }

        /// <summary>Shows a short explanation and keeps raw diagnostics in a collapsed details section.</summary>
        private void ExpandDiagnostics()
        {
            StopActivity();
            LocationPanel.Visibility = Visibility.Collapsed;
            Folder.Visibility = Visibility.Collapsed;
            ContentPanel.Margin = new Thickness(0);
            ContentPanel.MinHeight = 0;
            ResultText.Visibility = Visibility.Collapsed;
            FailurePanel.Visibility = Visibility.Visible;
            TechnicalDetails.Visibility = Visibility.Visible;
            var problem = diagnostics.Problem();
            Heading.Text = problem.Title;
            ProblemReason.Text = problem.Reason;
            ProblemSteps.Text = problem.Steps;
            ErrorDetailsText.Text = diagnostics.Describe();
            DiagnosticsPanel.Visibility = Visibility.Visible;
            ShowDiagnosticsButton.Visibility = Visibility.Collapsed;
            CopyDetailsButton.Visibility = Visibility.Visible;
        }

        /// <summary>Opens the diagnostic report at any point without changing the MSI operation.</summary>
        private void ShowDiagnostics(object sender, RoutedEventArgs e)
        {
            var report = new Window
            {
                Title = "Operit2 安装日志与诊断", Owner = this, Width = Math.Min(850, SystemParameters.WorkArea.Width - 40),
                Height = Math.Min(680, SystemParameters.WorkArea.Height - 40), WindowStartupLocation = WindowStartupLocation.CenterOwner,
                Content = new TextBox
                {
                    Text = diagnostics.Describe(), IsReadOnly = true, TextWrapping = TextWrapping.Wrap,
                    VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
                    Margin = new Thickness(16), Padding = new Thickness(12)
                }
            };
            report.Show();
        }

        /// <summary>Copies the complete diagnostic report and reports clipboard access failures.</summary>
        private void CopyDetails(object sender, RoutedEventArgs e)
        {
            try
            {
                Clipboard.SetText(diagnostics.Describe());
                if (finished) MainButton.Content = "已复制错误信息";
                else CopyDetailsButton.Content = "已复制错误信息";
            }
            catch (Exception error) { MessageBox.Show(this, "无法复制到剪贴板：" + error.Message + "\n可选中详情文本后按 Ctrl+C，或打开诊断日志。", "复制失败"); }
        }

        /// <summary>Opens the diagnostic file in the system-associated viewer.</summary>
        private void OpenDiagnosticLog(object sender, RoutedEventArgs e) { OpenDiagnosticPath(diagnostics.LogPath); }

        /// <summary>Opens the exact verbose MSI log supplied by Windows Installer.</summary>
        private void OpenMsiLog(object sender, RoutedEventArgs e) { OpenDiagnosticPath(diagnostics.MsiLogPath); }

        /// <summary>Opens the directory containing this operation's persistent diagnostic log.</summary>
        private void OpenLogFolder(object sender, RoutedEventArgs e) { OpenDiagnosticPath(Path.GetDirectoryName(diagnostics.LogPath)); }

        /// <summary>Reports file-association, missing-file, and permission errors without hiding them.</summary>
        private void OpenDiagnosticPath(string path)
        {
            try { Process.Start(new ProcessStartInfo(path) { UseShellExecute = true }); }
            catch (Exception error) { MessageBox.Show(this, "无法打开：" + path + "\n" + error.Message + "\n可以复制此路径到文件资源管理器中查看。", "无法打开日志", MessageBoxButton.OK, MessageBoxImage.Error); }
        }

        /// <summary>Shows a success, cancellation, or error result after the transaction ends.</summary>
        public void Complete(bool success)
        {
            running = false;
            finished = true;
            succeeded = success;
            CloseButton.IsEnabled = true;
            ChangeLocationButton.Visibility = Visibility.Collapsed;
            StopActivity();
            LocationPanel.Visibility = Visibility.Collapsed;
            ResultText.Visibility = Visibility.Visible;
            MainButton.IsEnabled = true;
            SecondaryButton.IsEnabled = true;
            SecondaryButton.Content = "完成";
            if (success)
            {
                Heading.Text = Operation == SetupOperation.Remove ? "卸载完成"
                    : Operation == SetupOperation.Update ? "更新完成" : Operation == SetupOperation.Repair ? "修复完成" : "安装完成";
                Description.Visibility = Visibility.Collapsed;
                ResultText.Text = Operation == SetupOperation.Remove
                    ? DeleteData ? "本机用户数据和 Operit2 凭据已删除。其他设备与云端的数据未被修改。" : "聊天记录和个人设置已保留。"
                    : Operation == SetupOperation.Update ? "聊天记录和个人设置已保留。"
                    : "你可以从桌面或开始菜单打开 Operit2。";
                if (diagnostics.CleanupWarningCount > 0)
                {
                    if (Operation == SetupOperation.Install) Heading.Text = "安装成功";
                    if (Operation == SetupOperation.Repair) Heading.Text = "修复成功";
                    Description.Visibility = Visibility.Visible;
                    Description.Text = SetupDiagnostics.CleanupWarning;
                    DiagnosticsPanel.Visibility = Visibility.Visible;
                }
                if (Operation == SetupOperation.Remove)
                {
                    LocationLabel.Text = "原安装位置";
                    SecondaryButton.Visibility = Visibility.Collapsed;
                }
                MainButton.Content = Operation == SetupOperation.Remove ? "完成" : "打开 Operit2";
            }
            else
            {
                bool canceled = CancelRequested && !diagnostics.HasErrors;
                ExpandDiagnostics();
                if (canceled)
                {
                    Heading.Text = "操作已取消";
                    FailurePanel.Visibility = Visibility.Collapsed;
                }
                Description.Text = canceled ? "安装程序已停止本次操作。" : "请按下面的提示处理。";
                Description.Visibility = canceled ? Visibility.Visible : Visibility.Collapsed;
                MainButton.Content = canceled ? "关闭" : "复制错误信息";
                CopyDetailsButton.Visibility = Visibility.Collapsed;
                SecondaryButton.Content = "关闭";
                SecondaryButton.Visibility = canceled ? Visibility.Collapsed : Visibility.Visible;
            }
            RevealContent();
        }
    }
}
