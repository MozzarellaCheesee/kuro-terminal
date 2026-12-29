import subprocess,time,sys,statistics
binary=sys.argv[1]
def sample(pid):
    cpu,rss=subprocess.check_output(['ps','-p',str(pid),'-o','time=,rss='],text=True).split()
    m,s=cpu.split(':')
    return int(m)*60+float(s),int(rss)/1024
data=[]
for i in range(3):
    start=time.monotonic()
    p=subprocess.Popen([binary,'--self-test'],stdout=subprocess.PIPE,text=True)
    for line in p.stdout:
        print(line,end='',flush=True)
        if line.strip()=='READY':
            startup=(time.monotonic()-start)*1000
            time.sleep(.45)
            t=time.monotonic()
            a,_=sample(p.pid)
            time.sleep(1.25)
            b,rss=sample(p.pid)
            cpu=(b-a)*100/(time.monotonic()-t)
        if line.startswith('elapsed_ms='):
            burst=float(line.split('=')[1])
    assert p.wait(timeout=10)==0 and line.strip()=='DONE'
    data.append((startup,rss,cpu,burst))
    print('startup_ms %.1f rss_MiB %.1f idle_cpu_pct %.2f output_ms %.0f'%data[-1],flush=True)
print('median startup_ms %.1f rss_MiB %.1f idle_cpu_pct %.2f output_ms %.0f'%tuple(map(statistics.median,zip(*data))))
