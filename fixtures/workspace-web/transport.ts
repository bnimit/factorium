export function headers(){
 return {Authorization: "Bearer "+location.hash.slice(1), "Content-Type":"application/json"}
}
