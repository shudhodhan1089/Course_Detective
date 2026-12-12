using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

internal static class Program
{
    [STAThread]
    private static int Main(string[] args)
    {
        var videoId = args.FirstOrDefault() ?? "M7lc1UVf-VE";
        if (!Regex.IsMatch(videoId, @"\A[A-Za-z0-9_-]{11}\z"))
        {
            Console.Error.WriteLine("Expected an 11-character YouTube video ID.");
            return 2;
        }
        var probeDir = Directory.CreateTempSubdirectory("cousredetective-probe-").FullName;
        try
        {
            ApplicationConfiguration.Initialize();
            using var window = new Form
            {
                Text = "CousreDetective playback probe",
                ClientSize = new Size(780, 620),
                MinimumSize = new Size(288, 260)
            };
            using var webView = new WebView2 { Dock = DockStyle.Fill };
            window.Controls.Add(webView);
            var initializationFailed = false;
            window.Shown += async (_, _) =>
            {
                try
                {
                    await StartProbe(webView, probeDir, videoId);
                }
                catch (Exception error)
                {
                    Console.Error.WriteLine($"WEBVIEW2_INIT_FAILED {error.GetType().Name}: {error.Message}");
                    initializationFailed = true;
                    window.Close();
                }
            };
            Application.Run(window);
            return initializationFailed ? 1 : 0;
        }
        finally
        {
            try { Directory.Delete(probeDir, recursive: true); }
            catch (IOException) { Console.Error.WriteLine($"Probe files remain in {probeDir}"); }
            catch (UnauthorizedAccessException) { Console.Error.WriteLine($"Probe files remain in {probeDir}"); }
        }
    }

    private static async Task StartProbe(WebView2 view, string probeDir, string videoId)
    {
        const string host = "com.hackthrough.cousredetective.probe";
        const string origin = "https://" + host;
        const string page = origin + "/player.html";
        var fallback = $"https://www.youtube.com/watch?v={videoId}&t=15s";
        var contentDir = Directory.CreateDirectory(Path.Combine(probeDir, "site")).FullName;
        var html = File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "player.html"))
            .Replace("VIDEO_ID", videoId)
            .Replace("PROBE_START", "15")
            .Replace("PROBE_END", "25")
            .Replace("PLAYER_ORIGIN", origin);
        File.WriteAllText(Path.Combine(contentDir, "player.html"), html);

        var environment = await CoreWebView2Environment.CreateAsync(
            userDataFolder: Path.Combine(probeDir, "profile"));
        await view.EnsureCoreWebView2Async(environment);
        var core = view.CoreWebView2;
        core.Settings.AreHostObjectsAllowed = false;
        core.SetVirtualHostNameToFolderMapping(host, contentDir, CoreWebView2HostResourceAccessKind.Deny);
        core.NavigationStarting += (_, args) => args.Cancel = args.Uri != page;
        core.WebMessageReceived += (_, args) =>
        {
            if (args.Source == page) Console.WriteLine(args.TryGetWebMessageAsString());
        };
        core.NewWindowRequested += (_, args) =>
        {
            args.Handled = true;
            if (!args.IsUserInitiated || args.Uri != fallback) return;
            try
            {
                Process.Start(new ProcessStartInfo(fallback) { UseShellExecute = true });
                Console.WriteLine("FALLBACK_OPEN_REQUESTED");
            }
            catch (System.ComponentModel.Win32Exception)
            {
                Console.WriteLine("FALLBACK_OPEN_FAILED");
            }
        };
        core.ProcessFailed += (_, args) => Console.WriteLine($"WEBVIEW2_PROCESS_FAILED {args.ProcessFailedKind}");
        Console.WriteLine($"WEBVIEW2_STARTED {RuntimeInformation.OSDescription} {environment.BrowserVersionString}");
        core.Navigate(page);
    }
}
