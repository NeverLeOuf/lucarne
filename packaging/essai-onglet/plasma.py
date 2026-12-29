# Faux serveur de notifications de Plasma, sur le bus privé : bulle de 5 s, puis « fermée toute seule ».
import gi,sys,time
from gi.repository import Gio,GLib
X='''<node><interface name="org.freedesktop.Notifications">
<method name="Notify"><arg type="s" direction="in"/><arg type="u" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="as" direction="in"/><arg type="a{sv}" direction="in"/><arg type="i" direction="in"/><arg type="u" direction="out"/></method>
<method name="CloseNotification"><arg type="u" direction="in"/></method>
<method name="GetCapabilities"><arg type="as" direction="out"/></method>
<method name="GetServerInformation"><arg type="s" direction="out"/><arg type="s" direction="out"/><arg type="s" direction="out"/><arg type="s" direction="out"/></method>
</interface><interface name="org.kde.NotificationManager"><method name="InvokeAction"><arg type="u" direction="in"/><arg type="s" direction="in"/></method></interface></node>'''
n=Gio.DBusNodeInfo.new_for_xml(X); at='/org/freedesktop/Notifications'; N='org.freedesktop.Notifications'
c=Gio.bus_get_sync(Gio.BusType.SESSION); k=[0]; live=set()
def log(*a): print(*a,flush=True)
def sig(m,v): c.emit_signal(None,at,N,m,v)
def gone(i,why):
    if i in live: live.discard(i); log('FERMEE',i,why); sig('NotificationClosed',GLib.Variant('(uu)',(i,why)))
    return False
def call(_c,s,p,i,m,a,inv):
    a=a.unpack()
    if m=='Notify':
        id=a[1] or k[0]+1; k[0]=max(k[0],id); live.add(id)
        log('NOTIFY',id,repr(a[0]),repr(a[3]),repr(a[4]),a[5],a[6].get('desktop-entry'),a[7])
        inv.return_value(GLib.Variant('(u)',(id,))); GLib.timeout_add(5000,gone,id,1)
    elif m=='CloseNotification': inv.return_value(None); gone(a[0],3)
    elif m=='GetCapabilities': inv.return_value(GLib.Variant('(as)',(['body','body-hyperlinks','body-markup','body-images','icon-static','actions','persistence','inline-reply'],)))
    elif m=='GetServerInformation': inv.return_value(GLib.Variant('(ssss)',('Plasma','KDE','6.8.4','1.2')))
    elif m=='InvokeAction': log('CLIC',a); inv.return_value(None); sig('ActionInvoked',GLib.Variant('(us)',(a[0],a[1])))
for i in n.interfaces: c.register_object(at,i,call,None,None)
Gio.bus_own_name_on_connection(c,N,0,None,None); log('pret'); GLib.MainLoop().run()
