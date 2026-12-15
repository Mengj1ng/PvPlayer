// SPDX-License-Identifier: AGPL-3.0-or-later
// The Explorer-style picker is available even on the Windows PowerShell 5.1 host.
using System;
using System.IO;
using System.Runtime.InteropServices;

public static class PvFolder {
    [ComImport, Guid("43826D1E-E718-42EE-BC55-A1E261C37BFE"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IShellItem {
        void BindToHandler(IntPtr context,ref Guid bhid,ref Guid iid,out IntPtr result);
        void GetParent(out IShellItem parent);
        void GetDisplayName(uint format,[MarshalAs(UnmanagedType.LPWStr)] out string path);
    }

    [ComImport, Guid("42F85136-DB7E-439C-85F1-E4075D135FC8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IFileDialog {
        [PreserveSig] int Show(IntPtr owner);
        void SetFileTypes(uint count,IntPtr types);
        void SetFileTypeIndex(uint i);
        void GetFileTypeIndex(out uint i);
        void Advise(IntPtr listener,out uint cookie);
        void Unadvise(uint cookie);
        void SetOptions(uint flags);
        void GetOptions(out uint flags);
        void SetDefaultFolder(IShellItem item);
        void SetFolder(IShellItem item);
        void GetFolder(out IShellItem item);
        void GetCurrentSelection(out IShellItem item);
        void SetFileName([MarshalAs(UnmanagedType.LPWStr)] string text);
        void GetFileName([MarshalAs(UnmanagedType.LPWStr)] out string text);
        void SetTitle([MarshalAs(UnmanagedType.LPWStr)] string title);
        void SetOkButtonLabel([MarshalAs(UnmanagedType.LPWStr)] string label);
        void SetFileNameLabel([MarshalAs(UnmanagedType.LPWStr)] string label);
        void GetResult(out IShellItem result);
    }
    [DllImport("shell32.dll", CharSet=CharSet.Unicode, ExactSpelling=true)]
    static extern int SHCreateItemFromParsingName(string path, IntPtr context, ref Guid iid, out IShellItem item);

    public static string Pick(IntPtr owner,string path,string title,string confirm) {
        Guid clsid=new Guid("DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7");
        var picker=(IFileDialog)Activator.CreateInstance(Type.GetTypeFromCLSID(clsid,true));
        IShellItem start=null, result=null;
        try {
            const uint PickFolders=0x20, FileSystem=0x40, PathMustExist=0x800, DontAddToRecent=0x2000000;
            uint options;
            picker.GetOptions(out options);
            picker.SetOptions(options|PickFolders|FileSystem|PathMustExist|DontAddToRecent);
            picker.SetTitle(title);
            picker.SetOkButtonLabel(confirm);
            try {
                string seed=Environment.ExpandEnvironmentVariables(path.Trim().Trim('"'));
                if(Path.IsPathRooted(seed) && !seed.StartsWith(@"\\",StringComparison.Ordinal)){
                    while(!String.IsNullOrEmpty(seed) && !Directory.Exists(seed))
                        seed=Path.GetDirectoryName(seed);
                    Guid iid=typeof(IShellItem).GUID;
                    if(!String.IsNullOrEmpty(seed) && SHCreateItemFromParsingName(seed,IntPtr.Zero,ref iid,out start)==0)
                        picker.SetFolder(start);
                }
            } catch(ArgumentException) {} catch(NotSupportedException) {} catch(IOException) {} catch(COMException) {}
            int hr=picker.Show(owner);
            if(hr==unchecked((int)0x800704C7)) return null; // ERROR_CANCELLED
            Marshal.ThrowExceptionForHR(hr);
            picker.GetResult(out result);
            string folder;
            result.GetDisplayName(0x80058000,out folder); // SIGDN_FILESYSPATH
            return String.Equals(Path.GetFileName(folder.TrimEnd('\\')),"PvPlayer",StringComparison.OrdinalIgnoreCase)
                ? folder : Path.Combine(folder,"PvPlayer");
        } finally {
            if(result!=null) Marshal.ReleaseComObject(result);
            if(start!=null) Marshal.ReleaseComObject(start);
            Marshal.ReleaseComObject(picker);
        }
    }
}
