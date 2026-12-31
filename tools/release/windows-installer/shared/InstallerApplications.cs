using System;
using System.ComponentModel;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;

namespace Operit.Installer
{
    public static class InstallerApplications
    {
        /// <summary>Closes processes holding MSI payload files, including DLL-only consumers outside the installation.</summary>
        public static void Close(IEnumerable<string> resources, Action<string> log)
        {
            string[] files = resources.Where(File.Exists).Distinct(StringComparer.OrdinalIgnoreCase).ToArray();
            if (files.Length == 0) return;
            var key = new StringBuilder(33);
            Check(RmStartSession(out uint session, 0, key));
            try
            {
                Check(RmRegisterResources(session, (uint)files.Length, files, 0, IntPtr.Zero, 0, null));
                log("正在关闭占用此安装副本文件的进程，登记文件数：" + files.Length);
                // RmForceShutdown lets Windows close applications that do not respond to session shutdown.
                uint result = RmShutdown(session, 1, IntPtr.Zero);
                const uint accessDenied = 5;
                const uint failShutdown = 351;
                if (result == accessDenied || result == failShutdown)
                    log("OperitCloseApplicationsRequiresElevation");
                Check(result);
                log("Windows Restart Manager 已完成关闭应用。");
            }
            finally { RmEndSession(session); }
        }

        /// <summary>Reports system shutdown failures before the installer changes application files.</summary>
        private static void Check(uint result)
        {
            if (result != 0)
                throw new Win32Exception((int)result, "无法自动关闭正在运行的 Operit2（系统错误 " + result
                    + "）。请右键任务栏右下角的 Operit2 图标，选择“退出”，再重新安装。若仍有后台进程，请在任务管理器中结束 Operit2。");
        }

        /// <summary>Creates an isolated Restart Manager session.</summary>
        [DllImport("rstrtmgr.dll", CharSet = CharSet.Unicode)]
        private static extern uint RmStartSession(out uint session, uint flags, StringBuilder key);

        /// <summary>Registers exact package resource paths rather than matching process names.</summary>
        [DllImport("rstrtmgr.dll", CharSet = CharSet.Unicode)]
        private static extern uint RmRegisterResources(uint session, uint fileCount, string[] files,
            uint applicationCount, IntPtr applications, uint serviceCount, string[] services);

        /// <summary>Requests Windows session shutdown for applications using the registered resource.</summary>
        [DllImport("rstrtmgr.dll")]
        private static extern uint RmShutdown(uint session, uint flags, IntPtr callback);

        /// <summary>Releases the Restart Manager session without restarting applications during installation.</summary>
        [DllImport("rstrtmgr.dll")]
        private static extern uint RmEndSession(uint session);
    }
}
