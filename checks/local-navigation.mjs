import * as Assert from 'node:assert/strict'
import * as Fs from 'node:fs'
import * as Vm from 'node:vm'
const source=Fs.readFileSync('apps/local/ui/app.js','utf8')
const render=source.slice(source.indexOf('function render() {'),source.indexOf('function disconnected('))
class Element {
  constructor(tag, text, className){this.tag=tag;this.textContent=text;this.className=className;this.children=[];this.scrollTop=0;this.scrollLeft=0}
  append(...children){this.children.push(...children)}
  replaceChildren(...children){this.children=children}
  setAttribute(){} addEventListener(){}
  find(className){return this.className===className?this:this.children.map(c=>c.find?.(className)).find(Boolean)}
}
function check(code){
  const app=new Element('div'),node=(...args)=>new Element(...args),noop=()=>{}
  const globals={state:{desk:{sources:{},scope:{organization:'org',project:'project'}},member:{owner:true,principal:'owner'}},view:'setup',search:'',
    $:selector=>selector==='#app'?app:app.find(selector.slice(1)),node,
    append:(parent,...children)=>{parent.append(...children);return parent},button:text=>node('button',text),badge:text=>node('span',text),
    visibleAttention:()=>[],currentDrafts:()=>[],proposals:()=>[],nav:noop,settings:noop,exportWorkspace:noop}
  for(const name of ['searchResults','today','attention','review','artifacts','crm','tasks','learning','memory','sources','team','setup','hands','sessions','conversation','rolesView'])globals[name]=noop
  const context=Vm.createContext(globals)
  Vm.runInContext(code+'\nrender()',context)
  Assert.equal(app.find('sidebar').scrollTop,0)
  Assert.equal(app.find('nav').scrollLeft,0)
  for(const [top,left] of [[190,0],[0,850],[240,17]]){
    app.find('sidebar').scrollTop=top;app.find('nav').scrollLeft=left
    const previous=app.children[0]
    Vm.runInContext('render()',context)
    Assert.notEqual(app.children[0],previous)
    Assert.equal(app.find('sidebar').scrollTop,top)
    Assert.equal(app.find('nav').scrollLeft,left)
  }
}
check(render)
const assignment='side.scrollTop=sidebarTop;navigation.scrollLeft=navigationLeft;'
Assert.ok(render.includes(assignment))
Assert.throws(()=>check(render.replace(assignment,'')),Assert.AssertionError)
Assert.match(Fs.readFileSync('apps/local/ui/style.css','utf8'),/\.sidebar\{[^}]*overflow-y:auto/)
console.log('PASS local navigation: first render and refresh retain desktop/mobile scroll; restoration mutation rejected')
