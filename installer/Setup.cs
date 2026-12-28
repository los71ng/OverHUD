// OverHUD — installer (setup) and uninstaller.
//
// Built with the C# compiler included in .NET Framework 4.x (csc.exe),
// which is available on any Windows 10/11. The application executable
// (overhud.exe) is embedded into the installer as a managed resource
// "OverHUDPayload".
//
// Features:
//   * installation wizard: folder selection, desktop shortcut, launch after
//     installation;
//   * installs to %LOCALAPPDATA%\Programs\OverHUD (no administrator
//     rights required);
//   * Start menu and desktop shortcuts;
//   * registration in Windows "Apps & features" (HKCU Uninstall)
//     with the uninstall.exe uninstaller;
//   * silent mode: OverHUD-Setup.exe /S [/D=path]
//     and removal: uninstall.exe /S (or /uninstall);
//   * on upgrade, automatically closes the running copy of the app.
//
// C# 5 syntax (compiler from .NET Framework 4.8).

using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;
using Microsoft.Win32;

[assembly: AssemblyTitle("OverHUD Setup")]
[assembly: AssemblyDescription("OverHUD installer")]
[assembly: AssemblyProduct("OverHUD")]
[assembly: AssemblyCompany("OverHUD")]
[assembly: AssemblyVersion("1.1.8.0")]
[assembly: AssemblyFileVersion("1.1.8.0")]

static class Program
{
    public const string AppName = "OverHUD";
    public const string AppExe = "overhud.exe";
    public const string UninstallExe = "uninstall.exe";
    public const string Version = "1.1.8";
    public const string RegistryKey = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\OverHUD";
    public const string PayloadResource = "OverHUDPayload";
    public const string AppProcessName = "overhud";

    [STAThread]
    static int Main(string[] args)
    {
        bool silent = HasArg(args, "/S") || HasArg(args, "/silent") || HasArg(args, "--silent");
        bool restart = HasArg(args, "/R") || HasArg(args, "/restart") || HasArg(args, "--restart");
        bool uninstall = HasArg(args, "/uninstall") || HasArg(args, "--uninstall") || IsUninstallerName();
        string dirArg = ArgValue(args, "/D=") ?? ArgValue(args, "--dir=");

        if (uninstall)
        {
            return RunUninstall(silent);
        }

        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);

        string defaultDir = string.IsNullOrEmpty(dirArg) ? Installer.DefaultInstallDir() : dirArg.Trim('"');
        if (silent)
        {
            try
            {
                // /R relaunches the installed app after a silent update.
                Installer.Install(defaultDir, true, restart, null);
                return 0;
            }
            catch (Exception error)
            {
                Console.Error.WriteLine(error.ToString());
                return 1;
            }
        }

        Application.Run(new SetupForm(defaultDir));
        return 0;
    }

    static bool IsUninstallerName()
    {
        try
        {
            string name = Path.GetFileNameWithoutExtension(Assembly.GetExecutingAssembly().Location);
            return string.Equals(name, "uninstall", StringComparison.OrdinalIgnoreCase);
        }
        catch
        {
            return false;
        }
    }

    static bool HasArg(string[] args, string flag)
    {
        foreach (string arg in args)
        {
            if (string.Equals(arg, flag, StringComparison.OrdinalIgnoreCase))
            {
                return true;
            }
        }
        return false;
    }

    static string ArgValue(string[] args, string prefix)
    {
        foreach (string arg in args)
        {
            if (arg.StartsWith(prefix, StringComparison.OrdinalIgnoreCase))
            {
                return arg.Substring(prefix.Length).Trim('"');
            }
        }
        return null;
    }

    static int RunUninstall(bool silent)
    {
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);

        if (!silent)
        {
            DialogResult answer = MessageBox.Show(
                "Uninstall OverHUD and its shortcuts?\n\nCrosshair settings in %APPDATA%\\crosshair-overlay will be kept.",
                "Uninstall OverHUD",
                MessageBoxButtons.YesNo,
                MessageBoxIcon.Question,
                MessageBoxDefaultButton.Button2);
            if (answer != DialogResult.Yes)
            {
                return 0;
            }
        }

        try
        {
            Installer.Uninstall();
            if (!silent)
            {
                MessageBox.Show(
                    "OverHUD has been uninstalled.",
                    "Uninstall complete",
                    MessageBoxButtons.OK,
                    MessageBoxIcon.Information);
            }
            return 0;
        }
        catch (Exception error)
        {
            if (!silent)
            {
                MessageBox.Show(
                    "Could not remove everything: " + error.Message,
                    "Uninstall error",
                    MessageBoxButtons.OK,
                    MessageBoxIcon.Error);
            }
            return 1;
        }
    }
}

static class Installer
{
    public static string DefaultInstallDir()
    {
        return Path.Combine(
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Programs"),
            "OverHUD");
    }

    public static string InstalledDir()
    {
        try
        {
            using (RegistryKey key = Registry.CurrentUser.OpenSubKey(Program.RegistryKey))
            {
                if (key != null)
                {
                    string location = key.GetValue("InstallLocation") as string;
                    if (!string.IsNullOrEmpty(location))
                    {
                        return location;
                    }
                }
            }
        }
        catch
        {
            // Registry is unavailable — fall back to the default path.
        }
        return DefaultInstallDir();
    }

    public static string StartMenuFolder
    {
        get
        {
            return Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.Programs),
                Program.AppName);
        }
    }

    public static string StartMenuShortcut
    {
        get { return Path.Combine(StartMenuFolder, Program.AppName + ".lnk"); }
    }

    public static string DesktopShortcut
    {
        get
        {
            return Path.Combine(
                Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),
                Program.AppName + ".lnk");
        }
    }

    /// Closes the running copy of the application so the exe can be overwritten.
    public static void StopRunningApp()
    {
        Process[] processes = Process.GetProcessesByName(Program.AppProcessName);
        foreach (Process process in processes)
        {
            try
            {
                if (process.MainWindowHandle != IntPtr.Zero && process.CloseMainWindow())
                {
                    process.WaitForExit(1500);
                }
                if (!process.HasExited)
                {
                    process.Kill();
                    process.WaitForExit(2000);
                }
            }
            catch
            {
                // The process has already exited or is unavailable.
            }
            finally
            {
                process.Dispose();
            }
        }
    }

    /// Installs the application into dir. status may be null.
    public static void Install(string dir, bool desktopShortcut, bool launch, Action<string> status)
    {
        if (string.IsNullOrEmpty(dir) || !Path.IsPathRooted(dir))
        {
            throw new InvalidOperationException("Specify a full installation path.");
        }
        dir = dir.TrimEnd('\\', '/');

        Report(status, "Closing the running app…");
        StopRunningApp();

        Report(status, "Creating the install folder…");
        Directory.CreateDirectory(dir);

        Report(status, "Extracting OverHUD…");
        string target = Path.Combine(dir, Program.AppExe);
        if (File.Exists(target))
        {
            File.SetAttributes(target, FileAttributes.Normal);
            File.Delete(target);
        }
        using (Stream resource = Assembly.GetExecutingAssembly().GetManifestResourceStream(Program.PayloadResource))
        {
            if (resource == null)
            {
                throw new InvalidOperationException("The installer payload is corrupted.");
            }
            using (FileStream output = new FileStream(target, FileMode.Create, FileAccess.Write, FileShare.None))
            {
                resource.CopyTo(output);
            }
        }

        Report(status, "Copying the uninstaller…");
        string selfExe = Assembly.GetExecutingAssembly().Location;
        string uninstaller = Path.Combine(dir, Program.UninstallExe);
        if (!string.Equals(Path.GetFullPath(selfExe), Path.GetFullPath(uninstaller), StringComparison.OrdinalIgnoreCase))
        {
            if (File.Exists(uninstaller))
            {
                File.SetAttributes(uninstaller, FileAttributes.Normal);
                File.Delete(uninstaller);
            }
            File.Copy(selfExe, uninstaller, true);
        }

        Report(status, "Creating shortcuts…");
        Directory.CreateDirectory(StartMenuFolder);
        CreateShortcut(StartMenuShortcut, target, dir, Program.AppName);
        if (desktopShortcut)
        {
            CreateShortcut(DesktopShortcut, target, dir, Program.AppName);
        }

        Report(status, "Registering the app...");
        WriteUninstallKey(dir, target, uninstaller);

        Report(status, "Refreshing icons...");
        RefreshShellIcons(dir, target, uninstaller);

        Report(status, "Done.");
        if (launch)
        {
            try
            {
                Process.Start(new ProcessStartInfo(target)
                {
                    WorkingDirectory = dir,
                    UseShellExecute = true
                });
            }
            catch
            {
                // The shortcut will still let the user launch the app manually.
            }
        }
    }

    public static void Uninstall()
    {
        string dir = InstalledDir();
        StopRunningApp();

        TryDeleteFile(StartMenuShortcut);
        TryDeleteDirectoryIfEmpty(StartMenuFolder);
        TryDeleteFile(DesktopShortcut);

        try
        {
            Registry.CurrentUser.DeleteSubKeyTree(Program.RegistryKey, false);
        }
        catch
        {
            // The key no longer exists.
        }

        string exe = Path.Combine(dir, Program.AppExe);
        string uninstaller = Path.Combine(dir, Program.UninstallExe);
        string selfExe = Assembly.GetExecutingAssembly().Location;

        // If this is the running uninstall.exe, it cannot be deleted before the
        // process exits — cmd will finish cleaning up the folder afterwards.
        if (File.Exists(exe))
        {
            TryDeleteFile(exe);
        }
        bool selfIsUninstaller = string.Equals(
            Path.GetFullPath(selfExe),
            Path.GetFullPath(uninstaller),
            StringComparison.OrdinalIgnoreCase);
        if (!selfIsUninstaller)
        {
            TryDeleteFile(uninstaller);
            TryDeleteDirectoryIfEmpty(dir);
            return;
        }

        // Schedule folder deletion: wait 2 seconds and remove everything.
        try
        {
            string quoted = dir.Replace("\"", "");
            ProcessStartInfo info = new ProcessStartInfo("cmd.exe",
                "/c ping 127.0.0.1 -n 3 > nul & rmdir /s /q \"" + quoted + "\"");
            info.CreateNoWindow = true;
            info.UseShellExecute = false;
            info.WindowStyle = ProcessWindowStyle.Hidden;
            Process.Start(info);
        }
        catch
        {
            // The folder will remain — the user can delete it manually.
        }
    }

    static void Report(Action<string> status, string text)
    {
        if (status != null)
        {
            status(text);
        }
    }

    static void WriteUninstallKey(string dir, string target, string uninstaller)
    {
        using (RegistryKey key = Registry.CurrentUser.CreateSubKey(Program.RegistryKey))
        {
            if (key == null)
            {
                throw new InvalidOperationException("Could not write the uninstall entry to the registry.");
            }
            key.SetValue("DisplayName", Program.AppName, RegistryValueKind.String);
            key.SetValue("DisplayVersion", Program.Version, RegistryValueKind.String);
            key.SetValue("Publisher", "OverHUD", RegistryValueKind.String);
            key.SetValue("InstallLocation", dir, RegistryValueKind.String);
            key.SetValue("DisplayIcon", target + ",0", RegistryValueKind.String);
            key.SetValue("UninstallString", "\"" + uninstaller + "\" /uninstall", RegistryValueKind.String);
            key.SetValue("QuietUninstallString", "\"" + uninstaller + "\" /uninstall /S", RegistryValueKind.String);
            key.SetValue("InstallDate", DateTime.Now.ToString("yyyyMMdd"), RegistryValueKind.String);
            key.SetValue("NoModify", 1, RegistryValueKind.DWord);
            key.SetValue("NoRepair", 1, RegistryValueKind.DWord);
            try
            {
                long bytes = new FileInfo(target).Length;
                key.SetValue("EstimatedSize", (int)Math.Max(1, bytes / 1024), RegistryValueKind.DWord);
            }
            catch
            {
                // Size is not critical.
            }
        }
    }

    static void CreateShortcut(string shortcutPath, string target, string workingDir, string description)
    {
        Type shellType = Type.GetTypeFromProgID("WScript.Shell");
        if (shellType == null)
        {
            throw new InvalidOperationException("WScript.Shell is not available for creating shortcuts.");
        }
        object shell = Activator.CreateInstance(shellType);
        object shortcut = shellType.InvokeMember(
            "CreateShortcut",
            BindingFlags.InvokeMethod,
            null,
            shell,
            new object[] { shortcutPath });
        Type shortcutType = shortcut.GetType();
        shortcutType.InvokeMember("TargetPath", BindingFlags.SetProperty, null, shortcut, new object[] { target });
        shortcutType.InvokeMember("WorkingDirectory", BindingFlags.SetProperty, null, shortcut, new object[] { workingDir });
        shortcutType.InvokeMember("Description", BindingFlags.SetProperty, null, shortcut, new object[] { description });
        shortcutType.InvokeMember("IconLocation", BindingFlags.SetProperty, null, shortcut, new object[] { target + ",0" });
        shortcutType.InvokeMember("Save", BindingFlags.InvokeMethod, null, shortcut, null);
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    static extern void SHChangeNotify(int eventId, uint flags, string item1, string item2);

    static string IconCacheKey(string path)
    {
        char[] chars = path.ToCharArray();
        for (int i = 0; i < chars.Length; i++)
        {
            char c = chars[i];
            bool plain = (c >= 'a' && c <= 'z')
                || (c >= 'A' && c <= 'Z')
                || (c >= '0' && c <= '9');
            if (!plain)
            {
                chars[i] = '_';
            }
        }
        return new string(chars);
    }

    // After replacing overhud.exe in place, Windows can keep showing a generic
    // icon in Start search / taskbar / Alt+Tab because its caches are keyed by
    // the exe path. Drop the Search AppIconCache entries for this install and
    // notify the shell so Explorer re-reads the embedded icon.
    static void RefreshShellIcons(string dir, string target, string uninstaller)
    {
        try
        {
            string local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            string cache = Path.Combine(
                local,
                @"Packages\Microsoft.Windows.Search_cw5n1h2txyewy\LocalState\AppIconCache");
            if (Directory.Exists(cache))
            {
                string targetKey = IconCacheKey(target);
                string uninstallerKey = IconCacheKey(uninstaller);
                foreach (string file in Directory.GetFiles(cache, "*", SearchOption.AllDirectories))
                {
                    string name = Path.GetFileName(file);
                    if (string.Equals(name, targetKey, StringComparison.OrdinalIgnoreCase)
                        || string.Equals(name, uninstallerKey, StringComparison.OrdinalIgnoreCase))
                    {
                        try
                        {
                            File.Delete(file);
                        }
                        catch
                        {
                        }
                    }
                }
            }
        }
        catch
        {
            // Cache cleanup is best-effort.
        }

        try
        {
            const uint SHCNF_PATHW = 0x0005;
            const uint SHCNF_IDLIST = 0x0000;
            const int SHCNE_UPDATEITEM = 0x00002000;
            const int SHCNE_ASSOCCHANGED = 0x08000000;
            SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, target, null);
            SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Installer.StartMenuShortcut, null);
            SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Installer.DesktopShortcut, null);
            SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, uninstaller, null);
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, null, null);
        }
        catch
        {
        }

        // Ask the shell to rebuild its icon cache without restarting Explorer.
        try
        {
            string ie4uinit = Path.Combine(Environment.SystemDirectory, "ie4uinit.exe");
            if (File.Exists(ie4uinit))
            {
                ProcessStartInfo info = new ProcessStartInfo(ie4uinit, "-show");
                info.CreateNoWindow = true;
                info.UseShellExecute = false;
                info.WindowStyle = ProcessWindowStyle.Hidden;
                Process.Start(info);
            }
        }
        catch
        {
        }
    }

    static void TryDeleteFile(string path)
    {
        try
        {
            if (File.Exists(path))
            {
                File.SetAttributes(path, FileAttributes.Normal);
                File.Delete(path);
            }
        }
        catch
        {
            // The file is busy or already deleted.
        }
    }

    static void TryDeleteDirectoryIfEmpty(string path)
    {
        try
        {
            if (Directory.Exists(path) && Directory.GetFileSystemEntries(path).Length == 0)
            {
                Directory.Delete(path);
            }
        }
        catch
        {
            // Not critical.
        }
    }
}

sealed class SetupForm : Form
{
    readonly TextBox dirBox = new TextBox();
    readonly Button browseButton = new Button();
    readonly CheckBox desktopCheck = new CheckBox();
    readonly CheckBox launchCheck = new CheckBox();
    readonly Button installButton = new Button();
    readonly Button cancelButton = new Button();
    readonly ProgressBar progress = new ProgressBar();
    readonly Label statusLabel = new Label();
    readonly Button doneButton = new Button();
    readonly Color accent = Color.FromArgb(0, 200, 100);
    readonly Color dark = Color.FromArgb(26, 26, 26);
    bool installed;

    public SetupForm(string defaultDir)
    {
        Text = "OverHUD Setup";
        try
        {
            // Use the OverHUD logo embedded in the setup exe for the window,
            // taskbar and Alt+Tab icon (WinForms otherwise shows a generic icon).
            Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath);
        }
        catch
        {
        }
        ShowIcon = true;
        ShowInTaskbar = true;
        FormBorderStyle = FormBorderStyle.FixedDialog;
        MaximizeBox = false;
        MinimizeBox = true;
        StartPosition = FormStartPosition.CenterScreen;
        ClientSize = new Size(580, 420);
        BackColor = Color.White;
        Font = new Font("Segoe UI", 9.5f);
        AutoScaleMode = AutoScaleMode.Dpi;

        Panel header = new Panel();
        header.Dock = DockStyle.Top;
        header.Height = 88;
        header.BackColor = dark;
        Controls.Add(header);

        Label title = new Label();
        title.Text = "OverHUD";
        title.ForeColor = Color.White;
        title.Font = new Font("Segoe UI", 20f, FontStyle.Bold);
        title.AutoSize = true;
        title.Location = new Point(24, 14);
        header.Controls.Add(title);

        Label subtitle = new Label();
        subtitle.Text = "Crosshair overlay for games · version " + Program.Version;
        subtitle.ForeColor = Color.FromArgb(200, 205, 212);
        subtitle.Font = new Font("Segoe UI", 10f);
        subtitle.AutoSize = true;
        subtitle.Location = new Point(27, 54);
        header.Controls.Add(subtitle);

        int y = 112;
        Label intro = new Label();
        intro.Text = "Setup will copy the app, create shortcuts and register it for removal in Windows.";
        intro.AutoSize = false;
        intro.Location = new Point(26, y);
        intro.Size = new Size(528, 40);
        Controls.Add(intro);
        y += 46;

        Label dirLabel = new Label();
        dirLabel.Text = "Install folder:";
        dirLabel.AutoSize = true;
        dirLabel.Location = new Point(26, y + 4);
        Controls.Add(dirLabel);

        dirBox.Text = defaultDir;
        dirBox.Location = new Point(150, y);
        dirBox.Size = new Size(320, 26);
        Controls.Add(dirBox);

        browseButton.Text = "Browse…";
        browseButton.Location = new Point(478, y - 1);
        browseButton.Size = new Size(76, 28);
        browseButton.FlatStyle = FlatStyle.Flat;
        browseButton.FlatAppearance.BorderColor = Color.FromArgb(200, 200, 200);
        browseButton.Click += delegate
        {
            using (FolderBrowserDialog dialog = new FolderBrowserDialog())
            {
                dialog.Description = "Where should OverHUD be installed?";
                dialog.SelectedPath = dirBox.Text;
                dialog.ShowNewFolderButton = true;
                if (dialog.ShowDialog(this) == DialogResult.OK)
                {
                    dirBox.Text = dialog.SelectedPath;
                }
            }
        };
        Controls.Add(browseButton);
        y += 46;

        desktopCheck.Text = "Create a desktop shortcut";
        desktopCheck.Checked = true;
        desktopCheck.AutoSize = true;
        desktopCheck.Location = new Point(150, y);
        Controls.Add(desktopCheck);
        y += 30;

        launchCheck.Text = "Launch OverHUD after installation";
        launchCheck.Checked = true;
        launchCheck.AutoSize = true;
        launchCheck.Location = new Point(150, y);
        Controls.Add(launchCheck);
        y += 40;

        Label note = new Label();
        note.Text = "Administrator rights are not required: the app installs into your user folder.\n" +
                    "Settings and the crosshair library are stored in %APPDATA%\\crosshair-overlay.";
        note.ForeColor = Color.FromArgb(110, 116, 124);
        note.AutoSize = false;
        note.Location = new Point(26, y);
        note.Size = new Size(528, 40);
        Controls.Add(note);
        y += 48;

        progress.Location = new Point(26, y);
        progress.Size = new Size(374, 6);
        progress.Style = ProgressBarStyle.Marquee;
        progress.Visible = false;
        Controls.Add(progress);

        statusLabel.Text = "";
        statusLabel.ForeColor = Color.FromArgb(110, 116, 124);
        statusLabel.AutoSize = false;
        statusLabel.Location = new Point(26, y + 12);
        statusLabel.Size = new Size(374, 22);
        Controls.Add(statusLabel);

        installButton.Text = "Install";
        installButton.FlatStyle = FlatStyle.Flat;
        installButton.FlatAppearance.BorderSize = 0;
        installButton.BackColor = accent;
        installButton.ForeColor = Color.FromArgb(7, 22, 13);
        installButton.Font = new Font("Segoe UI", 10f, FontStyle.Bold);
        installButton.Location = new Point(414, y - 4);
        installButton.Size = new Size(140, 36);
        installButton.Cursor = Cursors.Hand;
        installButton.Click += OnInstall;
        Controls.Add(installButton);

        cancelButton.Text = "Cancel";
        cancelButton.FlatStyle = FlatStyle.Flat;
        cancelButton.FlatAppearance.BorderColor = Color.FromArgb(200, 200, 200);
        cancelButton.Location = new Point(414, y + 42);
        cancelButton.Size = new Size(140, 32);
        cancelButton.Click += delegate { Close(); };
        Controls.Add(cancelButton);

        doneButton.Text = "Done";
        doneButton.FlatStyle = FlatStyle.Flat;
        doneButton.FlatAppearance.BorderSize = 0;
        doneButton.BackColor = accent;
        doneButton.ForeColor = Color.FromArgb(7, 22, 13);
        doneButton.Font = new Font("Segoe UI", 10f, FontStyle.Bold);
        doneButton.Location = new Point(414, y - 4);
        doneButton.Size = new Size(140, 36);
        doneButton.Visible = false;
        doneButton.Click += delegate { Close(); };
        Controls.Add(doneButton);
    }

    void SetStatus(string text)
    {
        if (InvokeRequired)
        {
            Invoke(new Action<string>(SetStatus), text);
            return;
        }
        statusLabel.Text = text;
        Application.DoEvents();
    }

    void OnInstall(object sender, EventArgs e)
    {
        string dir = dirBox.Text.Trim().Trim('"');
        if (dir.Length == 0 || !Path.IsPathRooted(dir))
        {
            MessageBox.Show(this, "Specify a full installation path.", "Installation", MessageBoxButtons.OK, MessageBoxIcon.Warning);
            return;
        }

        dirBox.Enabled = false;
        browseButton.Enabled = false;
        desktopCheck.Enabled = false;
        launchCheck.Enabled = false;
        installButton.Enabled = false;
        installButton.Visible = false;
        cancelButton.Enabled = false;
        progress.Visible = true;
        statusLabel.Text = "Preparing…";

        bool desktop = desktopCheck.Checked;
        bool launch = launchCheck.Checked;

        Thread worker = new Thread(delegate()
        {
            try
            {
                Installer.Install(dir, desktop, false, SetStatus);
                Invoke(new Action<bool>(OnInstalled), launch);
            }
            catch (Exception error)
            {
                Invoke(new Action<Exception>(OnFailed), error);
            }
        });
        worker.IsBackground = true;
        worker.Start();
    }

    void OnInstalled(bool launch)
    {
        installed = true;
        progress.Visible = false;
        statusLabel.Text = "Installed to " + dirBox.Text.Trim();
        cancelButton.Enabled = true;
        cancelButton.Visible = false;
        doneButton.Visible = true;
        doneButton.Focus();

        if (launch)
        {
            try
            {
                string exe = Path.Combine(dirBox.Text.Trim().Trim('"'), Program.AppExe);
                Process.Start(new ProcessStartInfo(exe)
                {
                    WorkingDirectory = dirBox.Text.Trim().Trim('"'),
                    UseShellExecute = true
                });
            }
            catch
            {
                // Launch it manually from the shortcut.
            }
        }
    }

    void OnFailed(Exception error)
    {
        progress.Visible = false;
        statusLabel.Text = "Installation failed.";
        dirBox.Enabled = true;
        browseButton.Enabled = true;
        desktopCheck.Enabled = true;
        launchCheck.Enabled = true;
        installButton.Enabled = true;
        installButton.Visible = true;
        cancelButton.Enabled = true;
        MessageBox.Show(this,
            "Could not install the app:\n\n" + error.Message,
            "Installation error",
            MessageBoxButtons.OK,
            MessageBoxIcon.Error);
    }

    protected override void OnFormClosing(FormClosingEventArgs e)
    {
        base.OnFormClosing(e);
        if (!installed && installButton.Visible == false && !cancelButton.Enabled)
        {
            // Installation is in progress — prevent closing the window midway.
            e.Cancel = true;
        }
    }
}
